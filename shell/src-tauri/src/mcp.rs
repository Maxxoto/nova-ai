//! Read-only local context MCP server (RFC-0020).
//!
//! The `mcp` subcommand of the shell binary speaks MCP JSON-RPC 2.0 over
//! newline-delimited stdio and exposes the local capture, memory and meeting
//! note stores to an external agent the user explicitly configured. It never
//! opens a window or a port, and every diagnostic goes to stderr so stdout
//! stays a clean protocol stream.

use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, Write};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};

use crate::capture_store::CaptureStore;
use crate::memory::{MemoryStore, MemoryType};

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
        let Some(object) = request.as_object() else {
            eprintln!("ruoxi mcp: invalid JSON-RPC request: not an object");
            return Some(error_response(
                Value::Null,
                -32600,
                "invalid request".to_string(),
            ));
        };
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            eprintln!("ruoxi mcp: invalid JSON-RPC request: missing method");
            let id = object.get("id").cloned().unwrap_or(Value::Null);
            return Some(error_response(id, -32600, "invalid request".to_string()));
        };
        let id = object.get("id").cloned();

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
            "tools/call" => Some(self.handle_tool_call(id, &request)),
            other => {
                eprintln!("ruoxi mcp: unknown method {other:?}");
                Some(error_response(
                    id,
                    -32601,
                    format!("method not found: {other}"),
                ))
            }
        }
    }

    /// The data directory the server reads: `--data-dir` when supplied, else
    /// the macOS app data directory for `com.ruoxi.shell` (RFC-0020 §5).
    fn resolved_data_dir(&self) -> PathBuf {
        let dir = match &self.data_dir {
            Some(dir) => dir.clone(),
            None => default_data_dir(),
        };
        if dir.is_absolute() {
            dir
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(&dir))
                .unwrap_or(dir)
        }
    }

    fn handle_tool_call(&self, id: Value, request: &Value) -> Value {
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let outcome = match name {
            "search_captures" => self.search_captures(&args),
            "get_capture" => self.get_capture(&args),
            "search_memory" => self.search_memory(&args),
            "list_meeting_notes" => self.list_meeting_notes(&args),
            "get_meeting_note" => self.get_meeting_note(&args),
            other => {
                eprintln!("ruoxi mcp: unknown tool {other:?}");
                return error_response(id, -32602, format!("unknown tool: {other}"));
            }
        };
        match outcome {
            Ok(value) => ok_response(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string(&value).unwrap_or_else(|_| "null".to_string())
                    }]
                }),
            ),
            Err(message) => {
                eprintln!("ruoxi mcp: tool {name} error: {message}");
                ok_response(
                    id,
                    json!({
                        "content": [{"type": "text", "text": message}],
                        "isError": true
                    }),
                )
            }
        }
    }

    fn search_captures(&self, args: &Value) -> Result<Value, String> {
        let query = arg_str(args, "query")?;
        let day = arg_str(args, "day")?;
        let app = arg_str(args, "app")?;
        let limit = arg_limit(args, 20, 50)?;
        let root = self.resolved_data_dir();
        let store = CaptureStore::open_read_only(&root).map_err(|e| e.to_string())?;
        let records = store
            .search_metadata(query.as_deref(), day.as_deref(), app.as_deref(), limit)
            .map_err(|e| e.to_string())?;
        let captures: Vec<Value> = records
            .iter()
            .map(|record| {
                json!({
                    "capture_id": &record.capture_id,
                    "ts": record.ts,
                    "day": &record.day,
                    "scope": &record.scope,
                    "app": &record.app,
                    "window_title": &record.window_title,
                    "w_px": record.w_px,
                    "h_px": record.h_px,
                    "path": &record.path
                })
            })
            .collect();
        Ok(json!({"captures": captures}))
    }

    fn get_capture(&self, args: &Value) -> Result<Value, String> {
        let capture_id = arg_str(args, "capture_id")?
            .filter(|id| !id.is_empty())
            .ok_or_else(|| "capture_id is required".to_string())?;
        let root = self.resolved_data_dir();
        let store = CaptureStore::open_read_only(&root).map_err(|e| e.to_string())?;
        let record = store
            .lookup(&capture_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("capture {capture_id} not found"))?;
        let abs_path = capture_abs_path(&root, &record.path)?;
        let mut value = serde_json::to_value(&record).map_err(|e| e.to_string())?;
        value["abs_path"] = json!(abs_path.display().to_string());
        Ok(value)
    }

    fn list_meeting_notes(&self, args: &Value) -> Result<Value, String> {
        let limit = arg_limit(args, 20, 100)? as usize;
        let vault = self.configured_vault()?;
        let mut days: Vec<(String, PathBuf)> = std::fs::read_dir(&vault)
            .map_err(|e| format!("read vault {}: {e}", vault.display()))?
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let day = name.strip_suffix(".md")?;
                if !is_day(day) {
                    return None;
                }
                match crate::meeting_note::daily_note(&vault, day) {
                    Ok(path) => Some((day.to_string(), path)),
                    Err(e) => {
                        eprintln!("ruoxi mcp: skipping vault note {day}: {e}");
                        None
                    }
                }
            })
            .collect();
        days.sort_by(|a, b| b.0.cmp(&a.0));

        let mut notes = Vec::new();
        for (day, path) in days {
            if notes.len() >= limit {
                break;
            }
            let text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(e) => {
                    eprintln!("ruoxi mcp: skipping vault note {day}: {e}");
                    continue;
                }
            };
            for (index, title) in collect_section_titles(&text).into_iter().enumerate() {
                if notes.len() >= limit {
                    break;
                }
                notes.push(json!({
                    "date": day,
                    "title": title,
                    "path": path.display().to_string(),
                    "section": index + 1
                }));
            }
        }
        Ok(json!({"notes": notes}))
    }

    fn get_meeting_note(&self, args: &Value) -> Result<Value, String> {
        let date = arg_str(args, "date")?
            .filter(|date| is_day(date))
            .ok_or_else(|| "date is required as YYYY-MM-DD".to_string())?;
        let wanted_title = arg_str(args, "title")?;
        let wanted_section = arg_section(args)?;
        let vault = self.configured_vault()?;
        let path = crate::meeting_note::daily_note(&vault, &date)?;
        let markdown = std::fs::read_to_string(&path)
            .map_err(|e| format!("meeting note for {date} not found: {e}"))?;
        let (title, markdown) = match (wanted_section, wanted_title) {
            (Some(position), wanted_title) => {
                let sections = collect_sections(&markdown);
                let count = sections.len();
                let (heading, section) = sections
                    .into_iter()
                    .nth(position - 1)
                    .ok_or_else(|| {
                        format!(
                            "meeting note {date} has no section {position} (it has {count} sections)"
                        )
                    })?;
                if let Some(wanted) = wanted_title {
                    if heading != wanted.trim() {
                        return Err(format!(
                            "section {position} of meeting note {date} is {heading:?}, not {:?}",
                            wanted.trim()
                        ));
                    }
                }
                (json!(heading), section)
            }
            (None, Some(title)) => {
                let wanted = title.trim();
                let sections = collect_sections(&markdown);
                let matches: Vec<(usize, &(String, String))> = sections
                    .iter()
                    .enumerate()
                    .filter(|(_, (heading, _))| heading == wanted)
                    .collect();
                match matches.as_slice() {
                    [] => {
                        return Err(format!("meeting note {date} has no section {title:?}"));
                    }
                    [(_, (heading, section))] => {
                        (json!(heading), section.clone())
                    }
                    _ => {
                        return Err(format!(
                            "meeting note {date} has {} sections titled {title:?}; pass section to choose one",
                            matches.len()
                        ));
                    }
                }
            }
            (None, None) => (Value::Null, markdown),
        };
        Ok(json!({
            "date": date,
            "title": title,
            "path": path.display().to_string(),
            "markdown": markdown
        }))
    }

    /// The configured vault, canonicalized and checked without creating or
    /// writing anything; absent settings mean no vault configured, while an
    /// unreadable or corrupt settings file is reported with its cause.
    fn configured_vault(&self) -> Result<PathBuf, String> {
        let path = self.resolved_data_dir().join("settings.json");
        let settings = crate::settings::read_path_checked(&path).map_err(|e| {
            eprintln!("ruoxi mcp: settings error: {e}");
            e
        })?;
        let vault = settings
            .unwrap_or_default()
            .vault_path
            .ok_or_else(|| "vault is not configured: no vault_path in settings.json".to_string())?;
        let root = vault
            .canonicalize()
            .map_err(|e| format!("configured vault {} is missing or unreadable: {e}", vault.display()))?;
        if !root.is_dir() {
            return Err(format!("configured vault {} is not a directory", vault.display()));
        }
        Ok(root)
    }

    fn search_memory(&self, args: &Value) -> Result<Value, String> {
        let query = arg_str(args, "query")?
            .filter(|query| !query.trim().is_empty())
            .ok_or_else(|| "query is required".to_string())?;
        let kinds = arg_memory_types(args, "types")?;
        let k = arg_clamped(args, "k", 5, 1, 10)?;
        let root = self.resolved_data_dir();
        let store = MemoryStore::open_read_only(&root).map_err(|e| e.to_string())?;
        let hits = store
            .search_read_only(&query, kinds.as_deref(), k as usize)
            .map_err(|e| e.to_string())?;
        Ok(json!({"hits": hits}))
    }
}

/// Whether `raw` is a `YYYY-MM-DD` date, the only shape a daily note name may
/// have. Keeps a crafted `date` argument from walking out of the vault.
fn is_day(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(u8::is_ascii_digit);
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let month: u32 = raw[5..7].parse().unwrap_or(0);
    let day: u32 = raw[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

/// The non-empty `## <title>` heading rule shared by listing and reading:
/// blank headings are skipped by both paths, so positions cannot drift
/// (RFC-0029 §4.2).
fn section_heading(line: &str) -> Option<&str> {
    line.strip_prefix("## ")
        .map(str::trim)
        .filter(|title| !title.is_empty())
}

/// The non-empty `## <title>` headings of a daily note in document order,
/// without reading or copying section bodies. Used by the listing path.
fn collect_section_titles(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .filter_map(section_heading)
        .map(str::to_string)
        .collect()
}

/// The non-empty `## <title>` sections of a daily note in document order:
/// each entry is the trimmed heading text and the section markdown including
/// its heading, with trailing blank lines trimmed. Listing and reading share
/// this one counting rule (RFC-0029 §4.2).
fn collect_sections(markdown: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in markdown.lines() {
        if line.starts_with("## ") {
            if let Some(done) = current.take() {
                sections.push(done);
            }
            if let Some(title) = section_heading(line) {
                let mut body = String::new();
                body.push_str(line);
                body.push('\n');
                current = Some((title.to_string(), body));
            }
            continue;
        }
        if let Some((_, body)) = current.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    if let Some(done) = current.take() {
        sections.push(done);
    }
    sections
        .into_iter()
        .map(|(title, body)| (title, body.trim_end().to_string()))
        .collect()
}

fn default_data_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library")
        .join("Application Support")
        .join("com.ruoxi.shell")
}

fn arg_str(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("argument {key} must be a string")),
    }
}

fn arg_section(args: &Value) -> Result<Option<usize>, String> {
    match args.get("section") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let raw = value
                .as_i64()
                .ok_or_else(|| "argument section must be a positive integer".to_string())?;
            if raw < 1 {
                return Err("argument section must be a positive integer".to_string());
            }
            let position = usize::try_from(raw)
                .map_err(|_| "argument section must be a positive integer".to_string())?;
            Ok(Some(position))
        }
    }
}

fn arg_limit(args: &Value, default: u64, max: u64) -> Result<u64, String> {
    arg_clamped(args, "limit", default, 1, max)
}

fn arg_clamped(
    args: &Value,
    key: &str,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_i64()
            .map(|n| n.clamp(min as i64, max as i64) as u64)
            .ok_or_else(|| format!("argument {key} must be an integer")),
    }
}

fn arg_memory_types(args: &Value, key: &str) -> Result<Option<Vec<MemoryType>>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut kinds = Vec::with_capacity(items.len());
            for item in items {
                let raw = item
                    .as_str()
                    .ok_or_else(|| format!("argument {key} must be an array of memory types"))?;
                let kind = MemoryType::from_wire(raw)
                    .ok_or_else(|| format!("unknown memory type: {raw}"))?;
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                }
            }
            Ok(Some(kinds))
        }
        Some(_) => Err(format!("argument {key} must be an array of memory types")),
    }
}

/// Resolves a stored relative capture path under the data directory, refusing
/// an absolute path or a `..` component that would escape it (RFC-0020 §6).
fn capture_abs_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let rel = Path::new(relative);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(format!("capture path {relative:?} escapes the data directory"));
    }
    Ok(root.join(rel))
}

fn ok_response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_response(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    })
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
            "description": "List meeting note sections from the configured vault, newest first; each entry carries a distinct 1-based section position within its day.",
            "inputSchema": {
                "type": "object",
                "properties": {"limit": {"type": "integer", "minimum": 1, "maximum": 100}}
            },
            "annotations": read_only.clone()
        }),
        json!({
            "name": "get_meeting_note",
            "description": "Read one day's meeting note markdown, one named section, or one section selected by its 1-based position from list_meeting_notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date": {"type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$"},
                    "title": {"type": "string"},
                    "section": {"type": "integer", "minimum": 1}
                },
                "required": ["date"]
            },
            "annotations": read_only
        }),
    ]
}

/// Whether the process arguments ask for the headless MCP subcommand.
pub fn is_mcp_command(args: &[OsString]) -> bool {
    args.first().map(|arg| arg == OsStr::new("mcp")) == Some(true)
}

/// Entry point for `nova-shell mcp [--data-dir <path>]`. Returns the exit code.
pub fn run_cli(args: &[OsString]) -> i32 {
    let mut data_dir = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].to_str() {
            Some("--data-dir") => {
                let Some(path) = args.get(i + 1) else {
                    eprintln!("ruoxi mcp: --data-dir needs a path");
                    return 2;
                };
                data_dir = Some(PathBuf::from(path));
                i += 2;
            }
            Some(other) => {
                eprintln!("ruoxi mcp: unknown argument {other:?}");
                return 2;
            }
            None => {
                eprintln!("ruoxi mcp: unknown non-UTF-8 argument {:?}", args[i]);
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
            OsString::from("mcp"),
            OsString::from("--data-dir"),
            OsString::from("/tmp/x"),
        ]));
        assert!(!is_mcp_command(&[]));
    }

    #[test]
    fn rejects_invalid_json_rpc_requests() {
        let input = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string(),
            json!(["not", "an", "object"]).to_string(),
            json!({"jsonrpc": "2.0", "id": 2}).to_string(),
        ]
        .join("\n")
            + "\n";
        let mut out = Vec::new();
        Server::new(None)
            .serve(Cursor::new(input), &mut out)
            .expect("serve");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 3);
        assert_eq!(responses[1]["error"]["code"], -32600);
        assert_eq!(responses[1]["id"], Value::Null);
        assert_eq!(responses[2]["error"]["code"], -32600);
        assert_eq!(responses[2]["id"], 2);
    }

    #[test]
    fn refuses_escaping_capture_paths_and_bad_cli_arguments() {
        let root = Path::new("/tmp/ruoxi-data");
        assert_eq!(
            capture_abs_path(root, "captures/2026-12-24/a.png").unwrap(),
            root.join("captures/2026-12-24/a.png")
        );
        for escaping in ["/etc/passwd", "../outside.png", "captures/../../x.png"] {
            assert!(
                capture_abs_path(root, escaping).is_err(),
                "{escaping} must be refused"
            );
        }

        assert_eq!(run_cli(&[OsString::from("--data-dir")]), 2);
        assert_eq!(run_cli(&[OsString::from("bogus")]), 2);
    }

    #[test]
    fn capture_tools_filter_and_lookup() {
        use crate::capture_store::{CaptureStore, NewCapture, Scope};

        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts_ms: u64, app: &str, title: &str, image: &[u8]| {
            store
                .insert(&NewCapture {
                    scope: Scope::Window,
                    ts_ms,
                    display_id: "1".to_string(),
                    app: Some(app.to_string()),
                    window_title: Some(title.to_string()),
                    w_px: 40,
                    h_px: 30,
                    scale: 2.0,
                    image: image.to_vec(),
                    ext: "png".to_string(),
                    auto: false,
                    selection: None,
                    target_pid: None,
                })
                .expect("insert")
                .record
        };
        let a = insert(1_758_211_353_000, "Terminal", "cargo test", b"first frame");
        let b = insert(1_758_211_354_000, "Preview", "Receipt", b"second frame");
        let c = insert(1_758_211_355_000, "Terminal", "zsh build", b"third frame");
        drop(store);

        let call = |name: &str, arguments: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": name, "arguments": arguments}
            })
            .to_string()
        };
        let input = [
            call("search_captures", json!({"query": "termin"})),
            call("search_captures", json!({"query": "ZSH B"})),
            call("search_captures", json!({"query": "terminal", "app": "Preview"})),
            call("search_captures", json!({"day": b.day, "app": "Preview"})),
            call("search_captures", json!({})),
            call("search_captures", json!({"limit": 2})),
            call("get_capture", json!({"capture_id": a.capture_id})),
            call("get_capture", json!({"capture_id": "cap_missing"})),
            call("nope", json!({})),
        ]
        .join("\n")
            + "\n";

        let mut out = Vec::new();
        Server::new(Some(dir.path().to_path_buf()))
            .serve(Cursor::new(input), &mut out)
            .expect("serve");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 9);

        let tool_payload = |response: &Value| -> Value {
            let text = response["result"]["content"][0]["text"]
                .as_str()
                .expect("text content");
            serde_json::from_str(text).expect("tool payload json")
        };
        let ids = |value: &Value| -> Vec<String> {
            value["captures"]
                .as_array()
                .expect("captures array")
                .iter()
                .map(|c| c["capture_id"].as_str().expect("capture_id").to_string())
                .collect()
        };

        // No filter: newest first, metadata only.
        let all = tool_payload(&responses[4]);
        assert_eq!(
            ids(&all),
            vec![
                c.capture_id.clone(),
                b.capture_id.clone(),
                a.capture_id.clone()
            ]
        );
        let first = &all["captures"][0];
        assert_eq!(first["ts"], c.ts);
        assert_eq!(first["day"], c.day);
        assert_eq!(first["scope"], "window");
        assert_eq!(first["app"], "Terminal");
        assert_eq!(first["window_title"], "zsh build");
        assert_eq!(first["path"], c.path);
        assert_eq!(first["w_px"], 40);
        assert_eq!(first["h_px"], 30);
        assert!(first.get("sha256").is_none(), "metadata only, no image bytes");
        assert!(first.get("image").is_none());

        // limit keeps the newest rows only.
        assert_eq!(
            ids(&tool_payload(&responses[5])),
            vec![c.capture_id.clone(), b.capture_id.clone()]
        );

        // Case-insensitive substring over capture_id, app and window_title.
        assert_eq!(
            ids(&tool_payload(&responses[0])),
            vec![c.capture_id.clone(), a.capture_id.clone()]
        );
        // The ZSH B query's space keeps it from matching a random capture id.
        assert_eq!(
            ids(&tool_payload(&responses[1])),
            vec![c.capture_id.clone()]
        );

        // Supplied filters are ANDed.
        assert!(ids(&tool_payload(&responses[2])).is_empty());

        // day + exact app.
        assert_eq!(
            ids(&tool_payload(&responses[3])),
            vec![b.capture_id.clone()]
        );

        // get_capture returns the record with its absolute image path.
        let fetched = tool_payload(&responses[6]);
        assert_eq!(fetched["capture_id"], a.capture_id);
        assert_eq!(fetched["window_title"], "cargo test");
        let abs = PathBuf::from(fetched["abs_path"].as_str().expect("abs_path"));
        assert!(abs.is_absolute());
        assert_eq!(abs, dir.path().join(&a.path));
        assert!(abs.exists());

        // A missing id is a tool error, not a crash.
        assert_eq!(responses[7]["result"]["isError"], true);
        assert!(responses[7]["result"]["content"][0]["text"].is_string());

        // An unknown tool is a JSON-RPC invalid-params error.
        assert_eq!(responses[8]["error"]["code"], -32602);
        assert!(responses[8].get("result").is_none());
    }

    #[test]
    fn memory_search_returns_cited_hits() {
        use crate::memory::{MemoryEntry, MemoryStore, MemoryType};

        let dir = tempfile::tempdir().expect("tempdir");
        let store = MemoryStore::open(dir.path()).expect("open");
        let mut semantic = MemoryEntry::new(
            MemoryType::Semantic,
            "# Facts\nquokka migration routes the estuary".to_string(),
        );
        semantic.origin = "user-save".to_string();
        semantic.source_refs = vec!["cap_quokka".to_string()];
        store.write(&semantic).expect("write semantic");
        let mut procedural = MemoryEntry::new(
            MemoryType::Procedural,
            "# Flow\ncheck quokka sightings weekly".to_string(),
        );
        procedural.origin = "user-save".to_string();
        procedural.source_refs = vec!["https://example.org/quokka".to_string()];
        store.write(&procedural).expect("write procedural");
        let mut archived = MemoryEntry::new(
            MemoryType::Semantic,
            "# Old\narchived quokka note".to_string(),
        );
        archived.origin = "user-save".to_string();
        store.write(&archived).expect("write archived");
        store.archive(&archived.id).expect("archive");
        drop(store);

        let call = |arguments: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "search_memory", "arguments": arguments}
            })
            .to_string()
        };
        let input = [
            call(json!({"query": "quokka"})),
            call(json!({"query": "quokka", "types": ["semantic"]})),
            call(json!({"query": "quokka", "types": ["episodic"]})),
            call(json!({"query": "quokka", "k": 0})),
            call(json!({"query": "quokka", "k": 99})),
            call(json!({"query": ""})),
            call(json!({})),
            call(json!({"query": "quokka", "types": ["bogus"]})),
        ]
        .join("\n")
            + "\n";

        let mut out = Vec::new();
        Server::new(Some(dir.path().to_path_buf()))
            .serve(Cursor::new(input), &mut out)
            .expect("serve");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 8);

        let tool_payload = |response: &Value| -> Value {
            let text = response["result"]["content"][0]["text"]
                .as_str()
                .expect("text content");
            serde_json::from_str(text).expect("tool payload json")
        };
        let hits_of = |response: &Value| -> Vec<Value> {
            tool_payload(response)["hits"]
                .as_array()
                .expect("hits array")
                .clone()
        };
        let hit_ids = |hits: &[Value]| -> Vec<String> {
            hits.iter()
                .map(|hit| hit["id"].as_str().expect("hit id").to_string())
                .collect()
        };

        // Both live notes match and archived notes are excluded.
        let all = hits_of(&responses[0]);
        assert_eq!(all.len(), 2);
        let all_ids = hit_ids(&all);
        assert!(all_ids.contains(&semantic.id));
        assert!(all_ids.contains(&procedural.id));
        assert!(!all_ids.contains(&archived.id));

        // Every hit carries the cited fields and its source refs.
        for hit in &all {
            assert!(hit["id"].is_string());
            assert!(hit["kind"].is_string());
            assert!(hit["created"].is_string());
            assert!(hit["snippet"].as_str().expect("snippet").contains("quokka"));
            assert!(hit["score"].is_number());
            assert!(hit["source_refs"].is_array());
        }
        let semantic_hit = all
            .iter()
            .find(|hit| hit["id"] == semantic.id)
            .expect("semantic hit");
        assert_eq!(semantic_hit["kind"], "semantic");
        assert_eq!(
            semantic_hit["source_refs"],
            json!(["cap_quokka"])
        );
        let procedural_hit = all
            .iter()
            .find(|hit| hit["id"] == procedural.id)
            .expect("procedural hit");
        assert_eq!(procedural_hit["kind"], "procedural");
        assert_eq!(
            procedural_hit["source_refs"],
            json!(["https://example.org/quokka"])
        );

        // The optional type filter narrows the result set.
        let semantic_only = hits_of(&responses[1]);
        assert_eq!(hit_ids(&semantic_only), vec![semantic.id.clone()]);
        assert!(hits_of(&responses[2]).is_empty());

        // k is clamped to 1..=10 rather than erroring.
        assert_eq!(hits_of(&responses[3]).len(), 1);
        assert_eq!(hits_of(&responses[4]).len(), 2);

        // A missing or empty query is a tool error, as is an unknown type.
        assert_eq!(responses[5]["result"]["isError"], true);
        assert_eq!(responses[6]["result"]["isError"], true);
        assert_eq!(responses[7]["result"]["isError"], true);

        // The read-only search never writes last_accessed back to the index.
        let reopened = MemoryStore::open(dir.path()).expect("reopen");
        let untouched = reopened
            .lookup(&semantic.id)
            .expect("lookup")
            .expect("semantic entry");
        assert!(untouched.last_accessed.is_none());
    }

    #[test]
    fn meeting_tools_list_and_read_vault_notes() {
        use std::fs;

        let dir = tempfile::tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        fs::create_dir(&vault).expect("vault dir");
        let vault = vault.canonicalize().expect("canonical vault");
        let day23 = "# 2026-12-23\n\n## Retro\n\n- shipped the capture filter\n";
        let day24 = "---\nsource: ruoxi\n---\n\n## Standup\n\ntalked about MCP\n\n## Planning\n\nnext steps are read-only\n";
        fs::write(vault.join("2026-12-23.md"), day23).expect("write 23");
        fs::write(vault.join("2026-12-24.md"), day24).expect("write 24");
        fs::create_dir(vault.join("2026-12-21.md")).expect("unreadable day note");
        fs::write(vault.join("notes.md"), "## Not a daily note\n").expect("write notes");
        fs::write(
            dir.path().join("settings.json"),
            json!({"vault_path": vault.to_string_lossy()}).to_string(),
        )
        .expect("write settings");

        // A day note that resolves out of the vault must be refused, never read.
        let outside = dir.path().join("outside.md");
        fs::write(&outside, "## Secret\n\nprivate\n").expect("outside");
        std::os::unix::fs::symlink(&outside, vault.join("2026-12-22.md")).expect("symlink");

        let call = |name: &str, arguments: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": name, "arguments": arguments}
            })
            .to_string()
        };
        let input = [
            call("list_meeting_notes", json!({})),
            call("list_meeting_notes", json!({"limit": 2})),
            call("get_meeting_note", json!({"date": "2026-12-24"})),
            call("get_meeting_note", json!({"date": "2026-12-23", "title": "Retro"})),
            call("get_meeting_note", json!({"date": "1999-01-01"})),
            call("get_meeting_note", json!({"date": "2026-12-23", "title": "Missing"})),
            call("get_meeting_note", json!({"date": "../../etc/passwd"})),
            call("get_meeting_note", json!({"date": "2026-12-22"})),
        ]
        .join("\n")
            + "\n";

        let mut out = Vec::new();
        Server::new(Some(dir.path().to_path_buf()))
            .serve(Cursor::new(input), &mut out)
            .expect("serve");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 8);

        let tool_payload = |response: &Value| -> Value {
            let text = response["result"]["content"][0]["text"]
                .as_str()
                .expect("text content");
            serde_json::from_str(text).expect("tool payload json")
        };
        let notes_of = |response: &Value| -> Vec<Value> {
            tool_payload(response)["notes"]
                .as_array()
                .expect("notes array")
                .clone()
        };

        // Newest date first, both sections of the newest day, then the older day.
        let all = notes_of(&responses[0]);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0]["date"], "2026-12-24");
        assert_eq!(all[0]["title"], "Standup");
        assert_eq!(all[1]["date"], "2026-12-24");
        assert_eq!(all[1]["title"], "Planning");
        assert_eq!(all[2]["date"], "2026-12-23");
        assert_eq!(all[2]["title"], "Retro");
        let listed_path = PathBuf::from(all[0]["path"].as_str().expect("path"));
        assert!(listed_path.is_absolute());
        assert_eq!(listed_path, vault.join("2026-12-24.md"));

        // The limit bounds the section count.
        let limited = notes_of(&responses[1]);
        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0]["title"], "Standup");
        assert_eq!(limited[1]["title"], "Planning");

        // A whole day's markdown is returned when no title is given.
        let whole = tool_payload(&responses[2]);
        assert_eq!(whole["date"], "2026-12-24");
        assert_eq!(whole["markdown"], day24);
        assert_eq!(whole["path"], listed_path.display().to_string());

        // With a title only that section's markdown is returned.
        let section = tool_payload(&responses[3]);
        assert_eq!(section["date"], "2026-12-23");
        assert_eq!(section["title"], "Retro");
        let markdown = section["markdown"].as_str().expect("section markdown");
        assert!(markdown.starts_with("## Retro"));
        assert!(markdown.contains("shipped the capture filter"));
        assert!(!markdown.contains("# 2026-12-23"));

        // Unknown date, unknown title, a traversal date and an escaping symlink are errors.
        for index in 4..8 {
            assert_eq!(
                responses[index]["result"]["isError"], true,
                "response {index}: {}",
                responses[index]
            );
        }
        assert!(responses[6]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text")
            .contains("date"));
        assert!(responses[7]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text")
            .contains("outside the vault"));

        // Unconfigured settings and a missing vault are named causes, not silent empties.
        let empty = tempfile::tempdir().expect("empty data dir");
        let mut unconfigured_out = Vec::new();
        let input = call("list_meeting_notes", json!({})) + "\n";
        Server::new(Some(empty.path().to_path_buf()))
            .serve(Cursor::new(input), &mut unconfigured_out)
            .expect("serve");
        let unconfigured = parse_lines(&unconfigured_out);
        assert_eq!(unconfigured[0]["result"]["isError"], true);
        assert!(unconfigured[0]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text")
            .contains("vault"));

        // A corrupt settings file is reported as a settings error, not as unconfigured.
        let corrupt = tempfile::tempdir().expect("corrupt data dir");
        fs::write(corrupt.path().join("settings.json"), "{not json").expect("corrupt settings");
        let mut corrupt_out = Vec::new();
        let input = call("list_meeting_notes", json!({})) + "\n";
        Server::new(Some(corrupt.path().to_path_buf()))
            .serve(Cursor::new(input), &mut corrupt_out)
            .expect("serve");
        let corrupt_responses = parse_lines(&corrupt_out);
        assert_eq!(corrupt_responses[0]["result"]["isError"], true);
        let message = corrupt_responses[0]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(message.contains("settings"), "{message}");

        // A configured vault that was deleted is a tool error naming it.
        let missing = tempfile::tempdir().expect("missing vault data dir");
        fs::write(
            missing.path().join("settings.json"),
            json!({"vault_path": dir.path().join("gone")}).to_string(),
        )
        .expect("settings");
        let mut missing_out = Vec::new();
        let input = call("get_meeting_note", json!({"date": "2026-12-24"})) + "\n";
        Server::new(Some(missing.path().to_path_buf()))
            .serve(Cursor::new(input), &mut missing_out)
            .expect("serve");
        let missing_responses = parse_lines(&missing_out);
        assert_eq!(missing_responses[0]["result"]["isError"], true);
        assert!(missing_responses[0]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text")
            .contains("vault"));
    }

    #[test]
    fn duplicate_titled_sections_are_listed_with_positions() {
        use std::fs;

        let dir = tempfile::tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        fs::create_dir(&vault).expect("vault dir");
        let vault = vault.canonicalize().expect("canonical vault");
        let day24 = "# 2026-12-24\n\n## Meeting\n\nfirst meeting\n\n##   \n\n## Meeting\n\nsecond meeting\n";
        let day23 = "# 2026-12-23\n\n## Retro\n\nshipped the capture filter\n";
        fs::write(vault.join("2026-12-24.md"), day24).expect("write 24");
        fs::write(vault.join("2026-12-23.md"), day23).expect("write 23");
        fs::write(
            dir.path().join("settings.json"),
            json!({"vault_path": vault.to_string_lossy()}).to_string(),
        )
        .expect("write settings");

        let call = |arguments: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "list_meeting_notes", "arguments": arguments}
            })
            .to_string()
        };
        let input = [call(json!({})), call(json!({"limit": 2}))].join("\n") + "\n";
        let mut out = Vec::new();
        Server::new(Some(dir.path().to_path_buf()))
            .serve(Cursor::new(input), &mut out)
            .expect("serve");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 2);

        let notes_of = |response: &Value| -> Vec<Value> {
            let text = response["result"]["content"][0]["text"]
                .as_str()
                .expect("text content");
            let payload: Value = serde_json::from_str(text).expect("tool payload json");
            payload["notes"].as_array().expect("notes array").clone()
        };

        let all = notes_of(&responses[0]);
        assert_eq!(all.len(), 3, "blank ## heading must be skipped");
        assert_eq!(all[0]["date"], "2026-12-24");
        assert_eq!(all[0]["title"], "Meeting");
        assert_eq!(all[0]["section"], 1);
        assert_eq!(all[1]["date"], "2026-12-24");
        assert_eq!(all[1]["title"], "Meeting");
        assert_eq!(all[1]["section"], 2);
        assert_eq!(all[2]["date"], "2026-12-23");
        assert_eq!(all[2]["title"], "Retro");
        assert_eq!(all[2]["section"], 1, "positions restart within each day");
        for entry in &all {
            assert!(entry["path"].as_str().is_some(), "path stays on each entry");
        }

        let limited = notes_of(&responses[1]);
        assert_eq!(limited.len(), 2, "limit still bounds the listed sections");
        assert_eq!(limited[0]["section"], 1);
        assert_eq!(limited[1]["section"], 2);
    }

    #[test]
    fn duplicate_titled_sections_are_readable_by_position() {
        use std::fs;

        let dir = tempfile::tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        fs::create_dir(&vault).expect("vault dir");
        let vault = vault.canonicalize().expect("canonical vault");
        let day24 = "# 2026-12-24\n\n## Meeting\n\nfirst meeting\n\n##   \n\n## Meeting\n\nsecond meeting\n";
        let day22 = "# 2026-12-22\n\njust a note with no sections\n";
        fs::write(vault.join("2026-12-24.md"), day24).expect("write 24");
        fs::write(vault.join("2026-12-22.md"), day22).expect("write 22");
        fs::write(
            dir.path().join("settings.json"),
            json!({"vault_path": vault.to_string_lossy()}).to_string(),
        )
        .expect("write settings");

        let call = |arguments: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "get_meeting_note", "arguments": arguments}
            })
            .to_string()
        };
        let input = [
            call(json!({"date": "2026-12-24", "section": 1})),
            call(json!({"date": "2026-12-24", "section": 2})),
            call(json!({"date": "2026-12-24", "section": 2, "title": "Meeting"})),
            call(json!({"date": "2026-12-24", "section": 1, "title": "Retro"})),
            call(json!({"date": "2026-12-24", "section": 0})),
            call(json!({"date": "2026-12-24", "section": -1})),
            call(json!({"date": "2026-12-24", "section": "2"})),
            call(json!({"date": "2026-12-24", "section": 1.5})),
            call(json!({"date": "2026-12-24", "section": 3})),
            call(json!({"date": "2026-12-22", "section": 1})),
        ]
        .join("\n")
            + "\n";
        let mut out = Vec::new();
        Server::new(Some(dir.path().to_path_buf()))
            .serve(Cursor::new(input), &mut out)
            .expect("serve");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 10);

        let tool_payload = |response: &Value| -> Value {
            let text = response["result"]["content"][0]["text"]
                .as_str()
                .expect("text content");
            serde_json::from_str(text).expect("tool payload json")
        };

        let first = tool_payload(&responses[0]);
        assert!(responses[0]["result"]["isError"].is_null());
        assert_eq!(first["title"], "Meeting");
        assert_eq!(first["markdown"], "## Meeting\n\nfirst meeting");

        let second = tool_payload(&responses[1]);
        assert!(responses[1]["result"]["isError"].is_null());
        assert_eq!(second["title"], "Meeting");
        assert_eq!(second["markdown"], "## Meeting\n\nsecond meeting");

        let agreed = tool_payload(&responses[2]);
        assert!(responses[2]["result"]["isError"].is_null());
        assert_eq!(agreed["markdown"], "## Meeting\n\nsecond meeting");

        for index in 3..10 {
            assert_eq!(
                responses[index]["result"]["isError"], true,
                "request {index} must be a tool error"
            );
            let message = responses[index]["result"]["content"][0]["text"]
                .as_str()
                .expect("error text");
            assert!(message.contains("section"), "{message}");
        }
        let mismatch = responses[3]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(mismatch.contains("Retro"), "{mismatch}");
        let out_of_range = responses[8]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(out_of_range.contains("2"), "{out_of_range}");
        let no_sections = responses[9]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(no_sections.contains("0 sections"), "{no_sections}");
    }

    #[test]
    fn read_only_local_tools_and_clean_stdout() {
        use crate::capture_store::{CaptureStore, NewCapture, Scope};
        use crate::memory::{MemoryEntry, MemoryStore, MemoryType};
        use std::fs;

        fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
            fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
                let mut entries: Vec<_> = fs::read_dir(dir)
                    .expect("read snapshot dir")
                    .map(|entry| entry.expect("snapshot entry").path())
                    .collect();
                entries.sort();
                for path in entries {
                    if path.is_dir() {
                        walk(root, &path, out);
                    } else {
                        let relative = path.strip_prefix(root).expect("relative path").to_path_buf();
                        out.push((relative, fs::read(&path).expect("snapshot bytes")));
                    }
                }
            }
            let mut out = Vec::new();
            walk(root, root, &mut out);
            out
        }

        let call = |name: &str, arguments: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": name, "arguments": arguments}
            })
            .to_string()
        };

        // Every advertised tool is one of the five read-only local tools and
        // carries only read-only, non-destructive, closed-world annotations.
        let tools = tool_definitions();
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
        for tool in &tools {
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            assert_eq!(tool["annotations"]["destructiveHint"], false);
            assert_eq!(tool["annotations"]["openWorldHint"], false);
        }

        // On an empty data directory (and on a path that does not exist yet)
        // every tool is a read-only error and nothing is created or migrated.
        let empty = tempfile::tempdir().expect("empty tempdir");
        let missing_dir = empty.path().join("not-created-yet");
        let input = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string(),
            call("search_captures", json!({"query": "anything"})),
            call("get_capture", json!({"capture_id": "cap_missing"})),
            call("search_memory", json!({"query": "anything"})),
            call("list_meeting_notes", json!({})),
            call("get_meeting_note", json!({"date": "2026-12-24"})),
            call("write_capture", json!({})),
            json!({"jsonrpc": "2.0", "id": 2, "method": "does/not-exist"}).to_string(),
            "{not json".to_string(),
        ]
        .join("\n")
            + "\n";
        let mut empty_out = Vec::new();
        Server::new(Some(missing_dir.clone()))
            .serve(Cursor::new(&input), &mut empty_out)
            .expect("serve on missing data dir");
        assert!(
            !missing_dir.exists(),
            "read-only server must not create the data directory"
        );

        // Every stdout line is valid JSON-RPC 2.0 and no diagnostic text leaks
        // into it, even after malformed input, unknown methods and tool errors.
        let raw = String::from_utf8(empty_out.clone()).expect("stdout utf8");
        for line in raw.lines() {
            let value: Value = serde_json::from_str(line).expect("stdout line is JSON-RPC");
            assert_eq!(value["jsonrpc"], "2.0");
        }
        assert!(!raw.contains("ruoxi mcp:"), "diagnostics belong on stderr");
        let empty_responses = parse_lines(&empty_out);
        assert_eq!(empty_responses.len(), 9);
        assert_eq!(empty_responses[0]["result"]["tools"].as_array().unwrap().len(), 5);
        let empty_payloads = [1usize, 3];
        for index in empty_payloads {
            assert!(
                empty_responses[index]["result"]["isError"].is_null(),
                "empty-dir read should answer with empty data, not a crash: {}",
                empty_responses[index]
            );
        }
        let empty_captures = serde_json::from_str::<Value>(
            empty_responses[1]["result"]["content"][0]["text"]
                .as_str()
                .expect("captures text"),
        )
        .expect("captures payload");
        assert_eq!(empty_captures["captures"], json!([]));
        let empty_hits = serde_json::from_str::<Value>(
            empty_responses[3]["result"]["content"][0]["text"]
                .as_str()
                .expect("hits text"),
        )
        .expect("hits payload");
        assert_eq!(empty_hits["hits"], json!([]));
        for index in [2usize, 4, 5] {
            assert_eq!(
                empty_responses[index]["result"]["isError"], true,
                "empty-dir tool call {index} must be a tool error"
            );
        }
        assert_eq!(empty_responses[6]["error"]["code"], -32602);
        assert_eq!(empty_responses[7]["error"]["code"], -32601);
        assert_eq!(empty_responses[8]["error"]["code"], -32700);
        assert_eq!(fs::read_dir(empty.path()).expect("read empty").count(), 0);

        // A populated data directory (capture store, memory store, settings
        // and vault note) stays byte-for-byte unchanged after every tool runs.
        let populated = tempfile::tempdir().expect("populated tempdir");
        let data_dir = populated.path();
        let vault = data_dir.join("vault");
        fs::create_dir(&vault).expect("vault dir");
        let vault = vault.canonicalize().expect("canonical vault");
        let note = "# 2026-12-24\n\n## Standup\n\nread-only check\n";
        fs::write(vault.join("2026-12-24.md"), note).expect("write note");
        fs::write(
            data_dir.join("settings.json"),
            json!({"vault_path": vault.to_string_lossy()}).to_string(),
        )
        .expect("write settings");

        let capture_store = CaptureStore::open(data_dir).expect("open captures");
        let saved = capture_store
            .insert(&NewCapture {
                scope: Scope::Window,
                ts_ms: 1_758_211_353_000,
                display_id: "1".to_string(),
                app: Some("Terminal".to_string()),
                window_title: Some("mcp read only".to_string()),
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"frame".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            })
            .expect("insert capture")
            .record;
        drop(capture_store);

        let memory_store = MemoryStore::open(data_dir).expect("open memory");
        let mut memory = MemoryEntry::new(
            MemoryType::Semantic,
            "# Facts\nquokka stays local".to_string(),
        );
        memory.origin = "user-save".to_string();
        memory.source_refs = vec!["cap_quokka".to_string()];
        memory_store.write(&memory).expect("write memory");
        drop(memory_store);

        let before = snapshot(data_dir);
        let input = [
            call("search_captures", json!({"query": "read"})),
            call("get_capture", json!({"capture_id": saved.capture_id})),
            call("search_memory", json!({"query": "quokka"})),
            call("list_meeting_notes", json!({})),
            call("get_meeting_note", json!({"date": "2026-12-24"})),
        ]
        .join("\n")
            + "\n";
        let mut out = Vec::new();
        Server::new(Some(data_dir.to_path_buf()))
            .serve(Cursor::new(input), &mut out)
            .expect("serve on populated data dir");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 5);
        for (index, response) in responses.iter().enumerate() {
            assert!(
                response["result"]["isError"].is_null(),
                "tool call {index} should succeed: {}",
                response
            );
            assert!(response["result"]["content"][0]["text"].is_string());
        }
        assert_eq!(
            snapshot(data_dir),
            before,
            "read-only MCP calls must not write, create, migrate or mutate stores, settings or vault notes"
        );
        assert_eq!(fs::read_to_string(vault.join("2026-12-24.md")).unwrap(), note);
    }

    #[test]
    fn duplicate_title_read_refuses_ambiguity() {
        use std::fs;

        let dir = tempfile::tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        fs::create_dir(&vault).expect("vault dir");
        let vault = vault.canonicalize().expect("canonical vault");
        let day24 = "# 2026-12-24\n\n## Meeting\n\nfirst meeting\n\n## Meeting\n\nsecond meeting\n\n## Retro\n\nretro body\n";
        let day23 = "# 2026-12-23\n\n## Meeting\n\nunique meeting\n";
        fs::write(vault.join("2026-12-24.md"), day24).expect("write 24");
        fs::write(vault.join("2026-12-23.md"), day23).expect("write 23");
        let outside = dir.path().join("outside.md");
        fs::write(&outside, "## Secret\n\nprivate\n").expect("outside");
        std::os::unix::fs::symlink(&outside, vault.join("2026-12-22.md")).expect("symlink");
        fs::write(
            dir.path().join("settings.json"),
            json!({"vault_path": vault.to_string_lossy()}).to_string(),
        )
        .expect("write settings");

        let call = |arguments: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "get_meeting_note", "arguments": arguments}
            })
            .to_string()
        };
        let input = [
            call(json!({"date": "2026-12-24", "title": "Meeting"})),
            call(json!({"date": "2026-12-24", "title": "Retro"})),
            call(json!({"date": "2026-12-24"})),
            call(json!({"date": "2026-12-23", "title": "Meeting"})),
            call(json!({"date": "1999-01-01", "title": "Meeting"})),
            call(json!({"date": "../../etc/passwd", "title": "Meeting"})),
            call(json!({"date": "2026-12-23", "title": "Missing"})),
            call(json!({"date": "2026-12-22", "title": "Secret"})),
        ]
        .join("\n")
            + "\n";
        let mut out = Vec::new();
        Server::new(Some(dir.path().to_path_buf()))
            .serve(Cursor::new(input), &mut out)
            .expect("serve");
        let responses = parse_lines(&out);
        assert_eq!(responses.len(), 8);

        let tool_payload = |response: &Value| -> Value {
            let text = response["result"]["content"][0]["text"]
                .as_str()
                .expect("text content");
            serde_json::from_str(text).expect("tool payload json")
        };

        // A duplicated title without a section is refused, naming the count and
        // the section argument instead of silently returning the first heading.
        assert_eq!(responses[0]["result"]["isError"], true);
        let ambiguous = responses[0]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(ambiguous.contains('2'), "{ambiguous}");
        assert!(ambiguous.contains("section"), "{ambiguous}");
        assert!(ambiguous.contains("Meeting"), "{ambiguous}");

        // A unique title still returns that section.
        assert!(responses[1]["result"]["isError"].is_null());
        let retro = tool_payload(&responses[1]);
        assert_eq!(retro["title"], "Retro");
        assert_eq!(retro["markdown"], "## Retro\n\nretro body");
        assert!(responses[3]["result"]["isError"].is_null());
        let unique = tool_payload(&responses[3]);
        assert_eq!(unique["title"], "Meeting");
        assert_eq!(unique["markdown"], "## Meeting\n\nunique meeting");

        // A whole-day read still returns the complete day markdown.
        assert!(responses[2]["result"]["isError"].is_null());
        let whole = tool_payload(&responses[2]);
        assert_eq!(whole["markdown"], day24);

        // Date, path and vault refusals behave as before.
        for index in 4..8 {
            assert_eq!(
                responses[index]["result"]["isError"], true,
                "request {index} must be a tool error"
            );
        }
        let traversal = responses[5]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(traversal.contains("date"), "{traversal}");
        let missing_title = responses[6]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(missing_title.contains("Missing"), "{missing_title}");
        let escaping = responses[7]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(escaping.contains("outside the vault"), "{escaping}");

        let empty = tempfile::tempdir().expect("empty data dir");
        let mut unconfigured_out = Vec::new();
        Server::new(Some(empty.path().to_path_buf()))
            .serve(
                Cursor::new(call(json!({"date": "2026-12-24", "title": "Meeting"})) + "\n"),
                &mut unconfigured_out,
            )
            .expect("serve unconfigured");
        let unconfigured = parse_lines(&unconfigured_out);
        assert_eq!(unconfigured[0]["result"]["isError"], true);
        assert!(unconfigured[0]["result"]["content"][0]["text"]
            .as_str()
            .expect("error text")
            .contains("vault"));
    }
}
