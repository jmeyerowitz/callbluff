use crate::config::Config;
use crate::git::find_repo_root;
use crate::model::Severity;
use crate::rules::all_rules;
use crate::verify::run_verify;
use crate::{run_check, run_scan};
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

pub fn serve_stdio(default_cwd: &Path) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_message(trimmed, default_cwd) {
            serde_json::to_writer(&mut out, &resp)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
    Ok(())
}

pub fn handle_message(raw: &str, default_cwd: &Path) -> Option<Value> {
    let req: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(err) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {
                    "code": -32700,
                    "message": format!("Parse error: {err}")
                }
            }));
        }
    };

    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications (no id) do not receive a JSON-RPC response.
    if id.is_none() || method == "notifications/initialized" {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    let result = match method {
        "initialize" => {
            let requested_proto = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("2024-11-05");
            let protocol_version = match requested_proto {
                "2025-03-26" | "2024-11-05" => requested_proto,
                _ => "2024-11-05",
            };
            Ok(json!({
                "protocolVersion": protocol_version,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "callbluff",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Ok(dispatch_tool(name, &args, default_cwd))
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    Some(match result {
        Ok(res) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": res
        }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message
            }
        }),
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "callbluff_check",
            "description": "Analyze git diff (staged, unstaged, untracked, or against a base ref) for AI test tampering, weakened assertions, self-mocking, and swallowed errors.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path inside the git repository (defaults to current working directory)"
                    },
                    "base": {
                        "type": "string",
                        "description": "Optional git base ref (e.g. main, origin/main). Defaults to HEAD."
                    },
                    "fail_on": {
                        "type": "string",
                        "enum": ["low", "medium", "high"],
                        "description": "Minimum severity threshold for passed=false (defaults to repo config or high)"
                    }
                }
            }
        },
        {
            "name": "callbluff_scan",
            "description": "Scan an entire repository or directory for existing AI testing shortcuts (tautological assertions, skipped tests, assertionless tests, swallowed catches, suppressions).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Directory to scan (defaults to current working directory)"
                    },
                    "fail_on": {
                        "type": "string",
                        "enum": ["low", "medium", "high"],
                        "description": "Minimum severity threshold for passed=false"
                    }
                }
            }
        },
        {
            "name": "callbluff_verify",
            "description": "Run behavioral Old-Test Replay (spec-drift) and Prove-Red (no-prove-red) verification in an isolated temporary git worktree.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path inside the git repository (defaults to current working directory)"
                    },
                    "base": {
                        "type": "string",
                        "description": "Optional git base ref (defaults to HEAD)"
                    },
                    "test_cmd": {
                        "type": "string",
                        "description": "Explicit test command (e.g. 'npx vitest run' or 'pytest')"
                    }
                }
            }
        },
        {
            "name": "callbluff_rules",
            "description": "List all built-in deterministic anti-cheat rules, severities, and scopes.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }
    ])
}

fn dispatch_tool(name: &str, args: &Value, default_cwd: &Path) -> Value {
    let res = match name {
        "callbluff_check" => exec_check(args, default_cwd),
        "callbluff_scan" => exec_scan(args, default_cwd),
        "callbluff_verify" => exec_verify(args, default_cwd),
        "callbluff_rules" => {
            serde_json::to_string_pretty(&all_rules()).map_err(anyhow::Error::from)
        }
        _ => Err(anyhow::anyhow!("Unknown tool: {name}")),
    };

    match res {
        Ok(text) => json!({
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }),
        Err(err) => json!({
            "content": [{ "type": "text", "text": format!("callbluff error: {err:#}") }],
            "isError": true
        }),
    }
}

fn resolve_target_path(args: &Value, default_cwd: &Path) -> PathBuf {
    match args.get("path").and_then(|v| v.as_str()) {
        Some(p) if !p.trim().is_empty() => {
            let pb = PathBuf::from(p);
            if pb.is_absolute() {
                pb
            } else {
                default_cwd.join(pb)
            }
        }
        _ => default_cwd.to_path_buf(),
    }
}

fn parse_severity(args: &Value) -> anyhow::Result<Option<Severity>> {
    let Some(s) = args.get("fail_on").and_then(|v| v.as_str()) else {
        return Ok(None);
    };
    match s.to_ascii_lowercase().as_str() {
        "low" => Ok(Some(Severity::Low)),
        "medium" => Ok(Some(Severity::Medium)),
        "high" => Ok(Some(Severity::High)),
        _ => anyhow::bail!("Invalid fail_on severity '{s}'; expected low, medium, or high"),
    }
}

fn exec_check(args: &Value, default_cwd: &Path) -> Result<String> {
    let target = resolve_target_path(args, default_cwd);
    let repo_root = find_repo_root(&target)?;
    let config = Config::load(&repo_root)?;
    let base = args.get("base").and_then(|v| v.as_str());
    let fail_on = parse_severity(args)?;
    let report = run_check(&repo_root, base, fail_on, &config)?;
    Ok(serde_json::to_string_pretty(&report)?)
}

fn exec_scan(args: &Value, default_cwd: &Path) -> Result<String> {
    let target = resolve_target_path(args, default_cwd);
    let config_root = find_repo_root(&target).unwrap_or_else(|_| target.clone());
    let config = Config::load(&config_root)?;
    let fail_on = parse_severity(args)?;
    let report = run_scan(&target, fail_on, &config)?;
    Ok(serde_json::to_string_pretty(&report)?)
}

fn exec_verify(args: &Value, default_cwd: &Path) -> Result<String> {
    let target = resolve_target_path(args, default_cwd);
    let repo_root = find_repo_root(&target)?;
    let config = Config::load(&repo_root)?;
    let base = args.get("base").and_then(|v| v.as_str());
    let test_cmd = args.get("test_cmd").and_then(|v| v.as_str());
    let report = run_verify(&repo_root, base, test_cmd, &config)?;
    Ok(serde_json::to_string_pretty(&report)?)
}
