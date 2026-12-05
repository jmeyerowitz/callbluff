use crate::hook::{
    install_antigravity_stop_hook, install_codex_mcp_toml, install_cursor_stop_hook,
    install_gemini_cli_settings, install_skill_file, install_stop_hook_json,
    read_json_object_or_empty, upsert_mcp_json, write_pretty_json,
};
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct SetupOptions {
    pub uninstall: bool,
    pub all: bool,
    pub home_override: Option<PathBuf>,
    pub bin_override: Option<String>,
}

pub fn run_setup(opts: &SetupOptions) -> Result<Vec<String>> {
    let home = match &opts.home_override {
        Some(h) => h.clone(),
        None => resolve_home_dir().context("Could not determine home directory")?,
    };

    if opts.uninstall {
        return uninstall_global(&home);
    }

    let bin = opts
        .bin_override
        .clone()
        .unwrap_or_else(resolve_installed_bin);
    let mut messages = Vec::new();
    let mut configured_any = false;

    // 1. Antigravity
    if opts.all || home.join(".gemini/config").exists() || home.join(".gemini/antigravity").exists()
    {
        configured_any = true;
        upsert_mcp_json(
            &home.join(".gemini/config/mcp_config.json"),
            "Antigravity",
            &bin,
        )?;
        install_antigravity_stop_hook(&home.join(".gemini/config/hooks.json"), &bin)?;
        install_skill_file(
            &home.join(".gemini/config/skills/callbluff/SKILL.md"),
            "Antigravity global skill",
        )?;
        messages.push(
            "✓ Antigravity detected → registered global MCP, Stop hook, and skill (~/.gemini/config/)"
                .to_string(),
        );
    }

    // 2. Claude Code
    if opts.all || home.join(".claude").exists() {
        configured_any = true;
        install_stop_hook_json(
            &home.join(".claude/settings.json"),
            "Claude Code",
            "Stop",
            &bin,
        )?;
        messages.push(
            "✓ Claude Code detected → added global Stop hook (~/.claude/settings.json)".to_string(),
        );
    }

    // 3. Cursor
    if opts.all || home.join(".cursor").exists() {
        configured_any = true;
        upsert_mcp_json(&home.join(".cursor/mcp.json"), "Cursor", &bin)?;
        install_cursor_stop_hook(&home.join(".cursor/hooks.json"), &bin)?;
        messages
            .push("✓ Cursor detected → added global MCP and stop hook (~/.cursor/)".to_string());
    }

    // 4. OpenAI Codex CLI
    if opts.all || home.join(".codex").exists() {
        configured_any = true;
        install_stop_hook_json(&home.join(".codex/hooks.json"), "Codex CLI", "Stop", &bin)?;
        install_codex_mcp_toml(&home.join(".codex/config.toml"), &bin)?;
        messages
            .push("✓ Codex CLI detected → added global Stop hook and MCP (~/.codex/)".to_string());
    }

    // 5. Gemini CLI
    let has_gemini_cli = home.join(".gemini/settings.json").exists()
        || (home.join(".gemini").exists() && command_exists("gemini"));
    if opts.all || has_gemini_cli {
        configured_any = true;
        install_gemini_cli_settings(&home.join(".gemini/settings.json"), &bin)?;
        messages.push(
            "✓ Gemini CLI detected → added global AfterAgent hook and MCP (~/.gemini/settings.json)"
                .to_string(),
        );
    }

    if !configured_any {
        messages.push("No AI coding tools detected in your home directory yet.".to_string());
        messages.push(
            "Run `callbluff setup --all` to pre-configure Antigravity, Claude Code, Cursor, Codex, and Gemini CLI."
                .to_string(),
        );
    } else {
        messages.push(String::new());
        messages.push(format!(
            "All set! callbluff ({bin}) now protects every git project automatically."
        ));
        messages.push(
            "Tip: run `callbluff scan` inside any existing project to audit old code, or `callbluff setup --uninstall` to undo."
                .to_string(),
        );
    }

    Ok(messages)
}

fn uninstall_global(home: &Path) -> Result<Vec<String>> {
    let mut messages = Vec::new();

    if remove_mcp_entry(&home.join(".gemini/config/mcp_config.json"))? {
        messages.push("Removed callbluff from ~/.gemini/config/mcp_config.json".to_string());
    }
    if remove_top_level_key(&home.join(".gemini/config/hooks.json"), "callbluff")? {
        messages.push("Removed callbluff from ~/.gemini/config/hooks.json".to_string());
    }
    let skill_dir = home.join(".gemini/config/skills/callbluff");
    if skill_dir.exists() {
        fs::remove_dir_all(&skill_dir)?;
        messages.push("Removed ~/.gemini/config/skills/callbluff".to_string());
    }

    if remove_hook_array_entries(&home.join(".claude/settings.json"), "Stop")? {
        messages.push("Removed callbluff Stop hook from ~/.claude/settings.json".to_string());
    }

    if remove_mcp_entry(&home.join(".cursor/mcp.json"))? {
        messages.push("Removed callbluff from ~/.cursor/mcp.json".to_string());
    }
    if remove_hook_array_entries(&home.join(".cursor/hooks.json"), "stop")? {
        messages.push("Removed callbluff stop hook from ~/.cursor/hooks.json".to_string());
    }

    if remove_hook_array_entries(&home.join(".codex/hooks.json"), "Stop")? {
        messages.push("Removed callbluff Stop hook from ~/.codex/hooks.json".to_string());
    }
    if remove_codex_toml_block(&home.join(".codex/config.toml"))? {
        messages.push("Removed callbluff MCP from ~/.codex/config.toml".to_string());
    }

    let mut gemini_changed = false;
    if remove_mcp_entry(&home.join(".gemini/settings.json"))? {
        gemini_changed = true;
    }
    if remove_hook_array_entries(&home.join(".gemini/settings.json"), "AfterAgent")? {
        gemini_changed = true;
    }
    if gemini_changed {
        messages.push("Removed callbluff from ~/.gemini/settings.json".to_string());
    }

    if messages.is_empty() {
        messages.push("No global callbluff configurations found to remove.".to_string());
    }

    Ok(messages)
}

fn remove_mcp_entry(path: &Path) -> Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let mut val = read_json_object_or_empty(path)?;
    let removed = val
        .as_object_mut()
        .and_then(|o| o.get_mut("mcpServers"))
        .and_then(|s| s.as_object_mut())
        .and_then(|m| m.remove("callbluff"))
        .is_some();
    if removed {
        write_pretty_json(path, &val)?;
    }
    Ok(removed)
}

fn remove_top_level_key(path: &Path, key: &str) -> Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let mut val = read_json_object_or_empty(path)?;
    let removed = val.as_object_mut().and_then(|o| o.remove(key)).is_some();
    if removed {
        write_pretty_json(path, &val)?;
    }
    Ok(removed)
}

fn remove_hook_array_entries(path: &Path, event_key: &str) -> Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let mut val = read_json_object_or_empty(path)?;
    let Some(arr) = val
        .as_object_mut()
        .and_then(|o| o.get_mut("hooks"))
        .and_then(|h| h.as_object_mut())
        .and_then(|h| h.get_mut(event_key))
        .and_then(|e| e.as_array_mut())
    else {
        return Ok(false);
    };
    let before = arr.len();
    arr.retain(|entry| !entry.to_string().contains("callbluff"));
    if arr.len() < before {
        write_pretty_json(path, &val)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn remove_codex_toml_block(path: &Path) -> Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let raw = fs::read_to_string(path)?;
    if !raw.contains("[mcp_servers.callbluff]") {
        return Ok(false);
    }

    let mut out = Vec::new();
    let mut skipping = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "[mcp_servers.callbluff]" {
            skipping = true;
            continue;
        }
        if skipping && trimmed.starts_with('[') {
            skipping = false;
        }
        if !skipping {
            out.push(line);
        }
    }
    let cleaned = out.join("\n").trim().to_string();
    let final_text = if cleaned.is_empty() {
        String::new()
    } else {
        format!("{cleaned}\n")
    };
    fs::write(path, final_text)?;
    Ok(true)
}

fn resolve_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn resolve_installed_bin() -> String {
    let exe = std::env::current_exe().ok();
    let exe_canon = exe.as_ref().and_then(|p| fs::canonicalize(p).ok());

    for candidate in ["/opt/homebrew/bin/callbluff", "/usr/local/bin/callbluff"] {
        let cand_path = Path::new(candidate);
        if cand_path.exists() {
            if let (Some(c_canon), Some(e_canon)) =
                (fs::canonicalize(cand_path).ok(), exe_canon.as_ref())
            {
                if &c_canon == e_canon {
                    return candidate.to_string();
                }
            }
        }
    }

    exe.map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "callbluff".to_string())
}

fn command_exists(cmd: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        let full = dir.join(cmd);
        full.is_file()
    })
}
