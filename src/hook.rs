use crate::config::Config;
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

pub fn init_hooks(repo_root: &Path, claude: bool, pre_commit: bool) -> Result<Vec<String>> {
    let install_claude = claude || !pre_commit;
    let mut actions = Vec::new();

    if install_claude {
        let claude_dir = repo_root.join(".claude");
        fs::create_dir_all(&claude_dir)?;
        let settings_path = claude_dir.join("settings.json");

        let mut root_val: Value = if settings_path.is_file() {
            let raw = fs::read_to_string(&settings_path)
                .with_context(|| format!("Failed reading {}", settings_path.display()))?;
            if raw.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&raw)
                    .with_context(|| format!("Invalid JSON in {}", settings_path.display()))?
            }
        } else {
            json!({})
        };

        let root_obj = root_val
            .as_object_mut()
            .context(".claude/settings.json root must be a JSON object")?;
        let hooks_val = root_obj.entry("hooks").or_insert_with(|| json!({}));
        let hooks_obj = hooks_val
            .as_object_mut()
            .context(".claude/settings.json hooks must be a JSON object")?;
        let stop_val = hooks_obj.entry("Stop").or_insert_with(|| json!([]));
        let stop_arr = stop_val
            .as_array_mut()
            .context(".claude/settings.json hooks.Stop must be an array")?;

        let already_installed = stop_arr
            .iter()
            .any(|entry| entry.to_string().contains("callbluff hook run"));

        if !already_installed {
            stop_arr.push(json!({
                "hooks": [
                    {
                        "type": "command",
                        "command": "callbluff hook run"
                    }
                ]
            }));
            let formatted = serde_json::to_string_pretty(&root_val)?;
            fs::write(&settings_path, format!("{formatted}\n"))?;
            actions.push(format!(
                "Added Claude Code Stop hook to {}",
                settings_path.display()
            ));
        } else {
            actions.push(format!(
                "Claude Code Stop hook already configured in {}",
                settings_path.display()
            ));
        }
    }

    if pre_commit {
        let hooks_dir = repo_root.join(".git/hooks");
        fs::create_dir_all(&hooks_dir)?;
        let hook_path = hooks_dir.join("pre-commit");

        if hook_path.is_file() {
            let existing = fs::read_to_string(&hook_path)?;
            if existing.contains("callbluff check") {
                actions.push(format!(
                    "Git pre-commit hook already invokes callbluff in {}",
                    hook_path.display()
                ));
            } else {
                let updated = format!("{}\ncallbluff check\n", existing.trim_end());
                fs::write(&hook_path, updated)?;
                make_executable(&hook_path)?;
                actions.push(format!(
                    "Appended `callbluff check` to {}",
                    hook_path.display()
                ));
            }
        } else {
            fs::write(&hook_path, "#!/usr/bin/env sh\nset -e\ncallbluff check\n")?;
            make_executable(&hook_path)?;
            actions.push(format!(
                "Installed git pre-commit hook at {}",
                hook_path.display()
            ));
        }
    }

    Ok(actions)
}

pub fn run_claude_hook(repo_root: &Path, max_blocks: usize) -> Result<i32> {
    let input = read_hook_stdin();
    let sid = sanitize_session_id(input.session_id.as_deref().unwrap_or("default"));
    let state_file = std::env::temp_dir().join(format!("callbluff-hook-{sid}.count"));

    let config = Config::load(repo_root)?;
    let report = run_check(repo_root, None, None, &config)?;

    if report.passed {
        let _ = fs::remove_file(&state_file);
        return Ok(0);
    }

    let prev_blocks: usize = fs::read_to_string(&state_file)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);

    if prev_blocks >= max_blocks {
        let _ = fs::remove_file(&state_file);
        eprintln!(
            "callbluff: {} shortcut(s) remain, but max block limit ({max_blocks}) reached; allowing stop.",
            report.findings.len()
        );
        return Ok(0);
    }

    let _ = fs::write(&state_file, (prev_blocks + 1).to_string());
    eprintln!("{}", reporter::render_hook(&report));
    Ok(2)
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
