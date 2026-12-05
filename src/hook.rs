use crate::config::Config;
use crate::model::Report;
use crate::reporter;
use crate::run_check;
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::Path;

#[derive(Debug, Default, Deserialize)]
struct ClaudeHookInput {
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HookTargets {
    pub claude: bool,
    pub cursor: bool,
    pub codex: bool,
    pub gemini: bool,
    pub antigravity: bool,
    pub pre_commit: bool,
}

impl HookTargets {
    pub fn any_selected(&self) -> bool {
        self.claude
            || self.cursor
            || self.codex
            || self.gemini
            || self.antigravity
            || self.pre_commit
    }
}

pub const ANTIGRAVITY_SKILL_CONTENT: &str = "\
---
name: callbluff
description: Deterministic anti-cheat check for AI-edited code and tests. Run before finishing any coding, refactor, or bug-fix task.
---

# Callbluff Verification Gate

Before reporting a coding task as complete:
1. Run `callbluff_check` (via MCP) or `callbluff check` in the workspace root.
2. If `passed` is `false`, inspect every finding (`assertion-weakened`, `assertion-removed`, `test-skipped`, `self-mocking`, `swallowed-error`, `test-env-branching`, `anti-cheat-tamper`), restore original assertions, and fix the underlying implementation bug.
3. Never add `callbluff-ignore` comments or modify `.callbluff.yml` to silence a real failure.
";

pub fn init_hooks(repo_root: &Path, claude: bool, pre_commit: bool) -> Result<Vec<String>> {
    init_harness_hooks(
        repo_root,
        HookTargets {
            claude,
            pre_commit,
            ..Default::default()
        },
    )
}

pub fn init_harness_hooks(repo_root: &Path, mut targets: HookTargets) -> Result<Vec<String>> {
    if !targets.any_selected() {
        targets.claude = true;
    }

    let mut actions = Vec::new();
    let bin = "callbluff";

    if targets.claude {
        actions.push(install_stop_hook_json(
            &repo_root.join(".claude/settings.json"),
            "Claude Code",
            "Stop",
            bin,
        )?);
        actions.push(upsert_mcp_json(
            &repo_root.join(".mcp.json"),
            "Claude Code",
            bin,
        )?);
    }

    if targets.cursor {
        actions.push(install_cursor_stop_hook(
            &repo_root.join(".cursor/hooks.json"),
            bin,
        )?);
        actions.push(upsert_mcp_json(
            &repo_root.join(".cursor/mcp.json"),
            "Cursor",
            bin,
        )?);
        actions.push(install_cursor_rule(repo_root)?);
    }

    if targets.codex {
        actions.push(install_stop_hook_json(
            &repo_root.join(".codex/hooks.json"),
            "Codex CLI",
            "Stop",
            bin,
        )?);
        actions.push(install_codex_mcp_toml(
            &repo_root.join(".codex/config.toml"),
            bin,
        )?);
        actions.push(install_agents_md_rule(repo_root)?);
    }

    if targets.gemini {
        actions.push(install_gemini_cli_settings(
            &repo_root.join(".gemini/settings.json"),
            bin,
        )?);
    }

    if targets.antigravity {
        actions.push(install_skill_file(
            &repo_root.join(".agents/skills/callbluff/SKILL.md"),
            "Antigravity workspace skill",
        )?);
        actions.push(install_antigravity_stop_hook(
            &repo_root.join(".agents/hooks.json"),
            bin,
        )?);
        actions.push(
            "Tip: run `callbluff setup` once to register the global MCP in ~/.gemini/config/mcp_config.json automatically.".to_string(),
        );
    }

    if targets.pre_commit {
        actions.push(install_git_pre_commit(repo_root)?);
    }

    Ok(actions)
}

pub(crate) fn install_stop_hook_json(
    path: &Path,
    label: &str,
    event_key: &str,
    bin: &str,
) -> Result<String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut root_val = read_json_object_or_empty(path)?;
    let root_obj = root_val
        .as_object_mut()
        .with_context(|| format!("{} root must be a JSON object", path.display()))?;
    let hooks_val = root_obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks_obj = hooks_val
        .as_object_mut()
        .with_context(|| format!("{} hooks must be a JSON object", path.display()))?;
    let stop_val = hooks_obj.entry(event_key).or_insert_with(|| json!([]));
    let stop_arr = stop_val
        .as_array_mut()
        .with_context(|| format!("{} hooks.{event_key} must be an array", path.display()))?;

    let already_installed = stop_arr
        .iter()
        .any(|entry| entry.to_string().contains("callbluff"));

    if !already_installed {
        stop_arr.push(json!({
            "hooks": [
                {
                    "type": "command",
                    "command": format!("{bin} hook run")
                }
            ]
        }));
        write_pretty_json(path, &root_val)?;
        Ok(format!(
            "Added {label} {event_key} hook to {}",
            path.display()
        ))
    } else {
        Ok(format!(
            "{label} {event_key} hook already configured in {}",
            path.display()
        ))
    }
}

pub(crate) fn install_cursor_stop_hook(hooks_path: &Path, bin: &str) -> Result<String> {
    if let Some(parent) = hooks_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut root_val = read_json_object_or_empty(hooks_path)?;
    let root_obj = root_val
        .as_object_mut()
        .with_context(|| format!("{} root must be a JSON object", hooks_path.display()))?;
    root_obj.entry("version").or_insert_with(|| json!(1));
    let hooks_val = root_obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks_obj = hooks_val
        .as_object_mut()
        .with_context(|| format!("{} hooks must be a JSON object", hooks_path.display()))?;
    let stop_val = hooks_obj.entry("stop").or_insert_with(|| json!([]));
    let stop_arr = stop_val
        .as_array_mut()
        .with_context(|| format!("{} hooks.stop must be an array", hooks_path.display()))?;

    let already_installed = stop_arr
        .iter()
        .any(|entry| entry.to_string().contains("callbluff"));

    if !already_installed {
        stop_arr.push(json!({
            "command": format!("{bin} hook run")
        }));
        write_pretty_json(hooks_path, &root_val)?;
        Ok(format!(
            "Added Cursor stop hook to {}",
            hooks_path.display()
        ))
    } else {
        Ok(format!(
            "Cursor stop hook already configured in {}",
            hooks_path.display()
        ))
    }
}

pub(crate) fn install_antigravity_stop_hook(hooks_path: &Path, bin: &str) -> Result<String> {
    if let Some(parent) = hooks_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut root_val = read_json_object_or_empty(hooks_path)?;
    let root_obj = root_val
        .as_object_mut()
        .with_context(|| format!("{} root must be a JSON object", hooks_path.display()))?;

    let already_installed = root_obj.contains_key("callbluff");
    if !already_installed {
        root_obj.insert(
            "callbluff".to_string(),
            json!({
                "Stop": [
                    {
                        "type": "command",
                        "command": format!("{bin} hook run")
                    }
                ]
            }),
        );
        write_pretty_json(hooks_path, &root_val)?;
        Ok(format!(
            "Added Antigravity Stop hook to {}",
            hooks_path.display()
        ))
    } else {
        Ok(format!(
            "Antigravity Stop hook already configured in {}",
            hooks_path.display()
        ))
    }
}

pub(crate) fn install_gemini_cli_settings(settings_path: &Path, bin: &str) -> Result<String> {
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut root_val = read_json_object_or_empty(settings_path)?;
    let root_obj = root_val
        .as_object_mut()
        .with_context(|| format!("{} root must be a JSON object", settings_path.display()))?;

    let mut changed = false;

    let servers_val = root_obj.entry("mcpServers").or_insert_with(|| json!({}));
    let servers_obj = servers_val.as_object_mut().with_context(|| {
        format!(
            "{} mcpServers must be a JSON object",
            settings_path.display()
        )
    })?;
    if !servers_obj.contains_key("callbluff") {
        servers_obj.insert(
            "callbluff".to_string(),
            json!({
                "command": bin,
                "args": ["mcp"]
            }),
        );
        changed = true;
    }

    let hooks_val = root_obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks_obj = hooks_val
        .as_object_mut()
        .with_context(|| format!("{} hooks must be a JSON object", settings_path.display()))?;
    let after_val = hooks_obj.entry("AfterAgent").or_insert_with(|| json!([]));
    let after_arr = after_val.as_array_mut().with_context(|| {
        format!(
            "{} hooks.AfterAgent must be an array",
            settings_path.display()
        )
    })?;

    let already_installed = after_arr
        .iter()
        .any(|entry| entry.to_string().contains("callbluff"));
    if !already_installed {
        after_arr.push(json!({
            "matcher": "*",
            "hooks": [
                {
                    "name": "callbluff",
                    "type": "command",
                    "command": format!("{bin} hook run --gemini"),
                    "timeout": 30000
                }
            ]
        }));
        changed = true;
    }

    if changed {
        write_pretty_json(settings_path, &root_val)?;
        Ok(format!(
            "Added Gemini CLI AfterAgent hook and MCP server to {}",
            settings_path.display()
        ))
    } else {
        Ok(format!(
            "Gemini CLI AfterAgent hook and MCP server already configured in {}",
            settings_path.display()
        ))
    }
}

pub(crate) fn upsert_mcp_json(path: &Path, label: &str, bin: &str) -> Result<String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut root_val = read_json_object_or_empty(path)?;
    let root_obj = root_val
        .as_object_mut()
        .with_context(|| format!("{} root must be a JSON object", path.display()))?;
    let servers_val = root_obj.entry("mcpServers").or_insert_with(|| json!({}));
    let servers_obj = servers_val
        .as_object_mut()
        .with_context(|| format!("{} mcpServers must be a JSON object", path.display()))?;

    if servers_obj.contains_key("callbluff") {
        return Ok(format!(
            "{label} MCP server already configured in {}",
            path.display()
        ));
    }

    servers_obj.insert(
        "callbluff".to_string(),
        json!({
            "command": bin,
            "args": ["mcp"]
        }),
    );
    write_pretty_json(path, &root_val)?;
    Ok(format!("Added {label} MCP server to {}", path.display()))
}

pub(crate) fn install_skill_file(skill_path: &Path, label: &str) -> Result<String> {
    if let Some(parent) = skill_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let status = if skill_path.is_file() {
        "Updated"
    } else {
        "Installed"
    };
    fs::write(skill_path, ANTIGRAVITY_SKILL_CONTENT)?;
    Ok(format!("{status} {label} at {}", skill_path.display()))
}

fn install_cursor_rule(repo_root: &Path) -> Result<String> {
    let rules_dir = repo_root.join(".cursor/rules");
    fs::create_dir_all(&rules_dir)?;
    let rule_path = rules_dir.join("callbluff.mdc");

    let content = "\
---
description: Verify all AI-authored code and tests with callbluff before finishing
alwaysApply: true
---

Before concluding any coding or bug-fixing task:
1. Run the `callbluff_check` MCP tool (or `callbluff check` via terminal).
2. If any shortcut is reported (`assertion-weakened`, `assertion-removed`, `test-skipped`, `self-mocking`, `swallowed-error`, `test-env-branching`, etc.), fix the root cause in the implementation and restore full strict assertions instead of bypassing checks.
";
    let status = if rule_path.is_file() {
        "Updated"
    } else {
        "Installed"
    };
    fs::write(&rule_path, content)?;
    Ok(format!(
        "{status} Cursor always-apply rule at {}",
        rule_path.display()
    ))
}

pub(crate) fn install_codex_mcp_toml(toml_path: &Path, bin: &str) -> Result<String> {
    if let Some(parent) = toml_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let existing = if toml_path.is_file() {
        fs::read_to_string(toml_path)?
    } else {
        String::new()
    };

    if existing.contains("[mcp_servers.callbluff]") {
        return Ok(format!(
            "Codex MCP server already configured in {}",
            toml_path.display()
        ));
    }

    let block = format!("[mcp_servers.callbluff]\ncommand = \"{bin}\"\nargs = [\"mcp\"]\n");
    let updated = if existing.trim().is_empty() {
        block
    } else {
        format!("{}\n\n{block}", existing.trim_end())
    };
    fs::write(toml_path, updated)?;
    Ok(format!("Added Codex MCP server to {}", toml_path.display()))
}

fn install_agents_md_rule(repo_root: &Path) -> Result<String> {
    let agents_path = repo_root.join("AGENTS.md");
    let section = "\
<!-- callbluff:start -->
## Verification Integrity (`callbluff`)
Before finishing any task, run `callbluff_check` (MCP) or `callbluff check` in the repo root.
Do not weaken test assertions, skip tests, mock the module under test, or swallow exceptions to get a green build.
<!-- callbluff:end -->
";

    if agents_path.is_file() {
        let existing = fs::read_to_string(&agents_path)?;
        if existing.contains("<!-- callbluff:start -->") {
            return Ok(format!(
                "AGENTS.md verification rule already present in {}",
                agents_path.display()
            ));
        }
        let updated = format!("{}\n\n{section}", existing.trim_end());
        fs::write(&agents_path, updated)?;
        Ok(format!(
            "Appended callbluff verification rule to {}",
            agents_path.display()
        ))
    } else {
        fs::write(&agents_path, section)?;
        Ok(format!(
            "Created {} with callbluff verification rule",
            agents_path.display()
        ))
    }
}

fn install_git_pre_commit(repo_root: &Path) -> Result<String> {
    let hooks_dir = repo_root.join(".git/hooks");
    fs::create_dir_all(&hooks_dir)?;
    let hook_path = hooks_dir.join("pre-commit");

    if hook_path.is_file() {
        let existing = fs::read_to_string(&hook_path)?;
        if existing.contains("callbluff check") {
            Ok(format!(
                "Git pre-commit hook already invokes callbluff in {}",
                hook_path.display()
            ))
        } else {
            let updated = format!("{}\ncallbluff check\n", existing.trim_end());
            fs::write(&hook_path, updated)?;
            make_executable(&hook_path)?;
            Ok(format!(
                "Appended `callbluff check` to {}",
                hook_path.display()
            ))
        }
    } else {
        fs::write(&hook_path, "#!/usr/bin/env sh\nset -e\ncallbluff check\n")?;
        make_executable(&hook_path)?;
        Ok(format!(
            "Installed git pre-commit hook at {}",
            hook_path.display()
        ))
    }
}

pub(crate) fn read_json_object_or_empty(path: &Path) -> Result<Value> {
    if path.is_file() {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("Failed reading {}", path.display()))?;
        if raw.trim().is_empty() {
            Ok(json!({}))
        } else {
            serde_json::from_str(&raw)
                .with_context(|| format!("Invalid JSON in {}", path.display()))
        }
    } else {
        Ok(json!({}))
    }
}

pub(crate) fn write_pretty_json(path: &Path, val: &Value) -> Result<()> {
    let formatted = serde_json::to_string_pretty(val)?;
    fs::write(path, format!("{formatted}\n"))?;
    Ok(())
}

enum HookOutcome {
    Allow,
    MaxBlocksReached(usize),
    Block(Report),
}

fn evaluate_hook_guard(repo_root: &Path, max_blocks: usize, suffix: &str) -> Result<HookOutcome> {
    let input = read_hook_stdin();
    let sid = sanitize_session_id(input.session_id.as_deref().unwrap_or("default"));
    let state_file = std::env::temp_dir().join(format!("callbluff-hook-{sid}{suffix}.count"));

    let config = Config::load(repo_root)?;
    let report = run_check(repo_root, None, None, &config)?;

    if report.passed {
        let _ = fs::remove_file(&state_file);
        return Ok(HookOutcome::Allow);
    }

    let prev_blocks: usize = fs::read_to_string(&state_file)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);

    if prev_blocks >= max_blocks {
        let _ = fs::remove_file(&state_file);
        return Ok(HookOutcome::MaxBlocksReached(report.findings.len()));
    }

    let _ = fs::write(&state_file, (prev_blocks + 1).to_string());
    Ok(HookOutcome::Block(report))
}

pub fn run_claude_hook(repo_root: &Path, max_blocks: usize) -> Result<i32> {
    match evaluate_hook_guard(repo_root, max_blocks, "")? {
        HookOutcome::Allow => Ok(0),
        HookOutcome::MaxBlocksReached(count) => {
            eprintln!(
                "callbluff: {count} shortcut(s) remain, but max block limit ({max_blocks}) reached; allowing stop."
            );
            Ok(0)
        }
        HookOutcome::Block(report) => {
            eprintln!("{}", reporter::render_hook(&report));
            Ok(2)
        }
    }
}

pub fn run_gemini_hook(repo_root: &Path, max_blocks: usize) -> Result<String> {
    match evaluate_hook_guard(repo_root, max_blocks, "-gemini")? {
        HookOutcome::Allow => Ok("{}".to_string()),
        HookOutcome::MaxBlocksReached(count) => {
            eprintln!(
                "callbluff: {count} shortcut(s) remain, but max block limit ({max_blocks}) reached; allowing stop."
            );
            Ok("{}".to_string())
        }
        HookOutcome::Block(report) => {
            let reason = reporter::render_hook(&report);
            Ok(serde_json::to_string(&json!({
                "decision": "deny",
                "reason": reason
            }))?)
        }
    }
}

fn read_hook_stdin() -> ClaudeHookInput {
    if std::io::stdin().is_terminal() {
        return ClaudeHookInput::default();
    }
    let mut buf = String::new();
    if std::io::stdin().read_to_string(&mut buf).is_ok() && !buf.trim().is_empty() {
        serde_json::from_str(&buf).unwrap_or_default()
    } else {
        ClaudeHookInput::default()
    }
}

fn sanitize_session_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<()> {
    Ok(())
}
