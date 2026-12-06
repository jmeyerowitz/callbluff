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
    pub dry_run: bool,
    pub antigravity: bool,
    pub claude: bool,
    pub cursor: bool,
    pub codex: bool,
    pub gemini: bool,
    pub home_override: Option<PathBuf>,
    pub bin_override: Option<String>,
}

impl SetupOptions {
    pub fn has_tool_filter(&self) -> bool {
        self.antigravity || self.claude || self.cursor || self.codex || self.gemini
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupTool {
    Antigravity,
    Claude,
    Cursor,
    Codex,
    Gemini,
}

#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub display_path: String,
    pub exists: bool,
    pub action: String,
}

#[derive(Debug, Clone)]
pub struct PlannedTool {
    pub tool: SetupTool,
    pub name: &'static str,
    pub files: Vec<PlannedFile>,
}

#[derive(Debug, Clone)]
pub struct SetupPlan {
    pub bin: String,
    pub uninstall: bool,
    pub tools: Vec<PlannedTool>,
}

pub fn plan_setup(opts: &SetupOptions) -> Result<SetupPlan> {
    let home = match &opts.home_override {
        Some(h) => h.clone(),
        None => resolve_home_dir().context("Could not determine home directory")?,
    };
    let bin = opts
        .bin_override
        .clone()
        .unwrap_or_else(resolve_installed_bin);

    let filtered = opts.has_tool_filter();
    let mut tools = Vec::new();

    if opts.uninstall {
        // Antigravity
        if !filtered || opts.antigravity {
            let mut files = Vec::new();
            if home.join(".gemini/config/mcp_config.json").is_file() {
                files.push(PlannedFile {
                    display_path: "~/.gemini/config/mcp_config.json".to_string(),
                    exists: true,
                    action: "remove callbluff MCP entry".to_string(),
                });
            }
            if home.join(".gemini/config/hooks.json").is_file() {
                files.push(PlannedFile {
                    display_path: "~/.gemini/config/hooks.json".to_string(),
                    exists: true,
                    action: "remove callbluff Stop hook".to_string(),
                });
            }
            if home.join(".gemini/config/skills/callbluff").exists() {
                files.push(PlannedFile {
                    display_path: "~/.gemini/config/skills/callbluff".to_string(),
                    exists: true,
                    action: "delete callbluff skill directory".to_string(),
                });
            }
            if !files.is_empty() {
                tools.push(PlannedTool {
                    tool: SetupTool::Antigravity,
                    name: "Antigravity",
                    files,
                });
            }
        }

        // Claude Code
        if (!filtered || opts.claude) && home.join(".claude/settings.json").is_file() {
            tools.push(PlannedTool {
                tool: SetupTool::Claude,
                name: "Claude Code",
                files: vec![PlannedFile {
                    display_path: "~/.claude/settings.json".to_string(),
                    exists: true,
                    action: "remove callbluff Stop hook".to_string(),
                }],
            });
        }

        // Cursor
        if !filtered || opts.cursor {
            let mut files = Vec::new();
            if home.join(".cursor/mcp.json").is_file() {
                files.push(PlannedFile {
                    display_path: "~/.cursor/mcp.json".to_string(),
                    exists: true,
                    action: "remove callbluff MCP entry".to_string(),
                });
            }
            if home.join(".cursor/hooks.json").is_file() {
                files.push(PlannedFile {
                    display_path: "~/.cursor/hooks.json".to_string(),
                    exists: true,
                    action: "remove callbluff stop hook".to_string(),
                });
            }
            if !files.is_empty() {
                tools.push(PlannedTool {
                    tool: SetupTool::Cursor,
                    name: "Cursor",
                    files,
                });
            }
        }

        // Codex CLI
        if !filtered || opts.codex {
            let mut files = Vec::new();
            if home.join(".codex/hooks.json").is_file() {
                files.push(PlannedFile {
                    display_path: "~/.codex/hooks.json".to_string(),
                    exists: true,
                    action: "remove callbluff Stop hook".to_string(),
                });
            }
            if home.join(".codex/config.toml").is_file() {
                files.push(PlannedFile {
                    display_path: "~/.codex/config.toml".to_string(),
                    exists: true,
                    action: "remove [mcp_servers.callbluff] block".to_string(),
                });
            }
            if !files.is_empty() {
                tools.push(PlannedTool {
                    tool: SetupTool::Codex,
                    name: "Codex CLI",
                    files,
                });
            }
        }

        // Gemini CLI
        if (!filtered || opts.gemini) && home.join(".gemini/settings.json").is_file() {
            tools.push(PlannedTool {
                tool: SetupTool::Gemini,
                name: "Gemini CLI",
                files: vec![PlannedFile {
                    display_path: "~/.gemini/settings.json".to_string(),
                    exists: true,
                    action: "remove callbluff AfterAgent hook and MCP entry".to_string(),
                }],
            });
        }

        return Ok(SetupPlan {
            bin,
            uninstall: true,
            tools,
        });
    }

    // Install mode
    let include_antigravity = if filtered {
        opts.antigravity
    } else {
        opts.all
            || home.join(".gemini/config").exists()
            || home.join(".gemini/antigravity").exists()
    };
    if include_antigravity {
        tools.push(PlannedTool {
            tool: SetupTool::Antigravity,
            name: "Antigravity",
            files: vec![
                PlannedFile {
                    display_path: "~/.gemini/config/mcp_config.json".to_string(),
                    exists: home.join(".gemini/config/mcp_config.json").exists(),
                    action: "register callbluff MCP server".to_string(),
                },
                PlannedFile {
                    display_path: "~/.gemini/config/hooks.json".to_string(),
                    exists: home.join(".gemini/config/hooks.json").exists(),
                    action: "add Stop hook (`callbluff hook run --antigravity`)".to_string(),
                },
                PlannedFile {
                    display_path: "~/.gemini/config/skills/callbluff/SKILL.md".to_string(),
                    exists: home
                        .join(".gemini/config/skills/callbluff/SKILL.md")
                        .exists(),
                    action: "install global callbluff skill".to_string(),
                },
            ],
        });
    }

    let include_claude = if filtered {
        opts.claude
    } else {
        opts.all || home.join(".claude").exists()
    };
    if include_claude {
        tools.push(PlannedTool {
            tool: SetupTool::Claude,
            name: "Claude Code",
            files: vec![PlannedFile {
                display_path: "~/.claude/settings.json".to_string(),
                exists: home.join(".claude/settings.json").exists(),
                action: "add Stop hook (`callbluff hook run`)".to_string(),
            }],
        });
    }

    let include_cursor = if filtered {
        opts.cursor
    } else {
        opts.all || home.join(".cursor").exists()
    };
    if include_cursor {
        tools.push(PlannedTool {
            tool: SetupTool::Cursor,
            name: "Cursor",
            files: vec![
                PlannedFile {
                    display_path: "~/.cursor/mcp.json".to_string(),
                    exists: home.join(".cursor/mcp.json").exists(),
                    action: "register callbluff MCP server".to_string(),
                },
                PlannedFile {
                    display_path: "~/.cursor/hooks.json".to_string(),
                    exists: home.join(".cursor/hooks.json").exists(),
                    action: "add stop hook (`callbluff hook run --cursor`)".to_string(),
                },
            ],
        });
    }

    let include_codex = if filtered {
        opts.codex
    } else {
        opts.all || home.join(".codex").exists()
    };
    if include_codex {
        tools.push(PlannedTool {
            tool: SetupTool::Codex,
            name: "Codex CLI",
            files: vec![
                PlannedFile {
                    display_path: "~/.codex/hooks.json".to_string(),
                    exists: home.join(".codex/hooks.json").exists(),
                    action: "add Stop hook (`callbluff hook run`)".to_string(),
                },
                PlannedFile {
                    display_path: "~/.codex/config.toml".to_string(),
                    exists: home.join(".codex/config.toml").exists(),
                    action: "register [mcp_servers.callbluff]".to_string(),
                },
            ],
        });
    }

    let has_gemini_cli = home.join(".gemini/settings.json").exists()
        || (home.join(".gemini").exists() && command_exists("gemini"));
    let include_gemini = if filtered {
        opts.gemini
    } else {
        opts.all || has_gemini_cli
    };
    if include_gemini {
        tools.push(PlannedTool {
            tool: SetupTool::Gemini,
            name: "Gemini CLI",
            files: vec![PlannedFile {
                display_path: "~/.gemini/settings.json".to_string(),
                exists: home.join(".gemini/settings.json").exists(),
                action: "add AfterAgent hook and callbluff MCP server".to_string(),
            }],
        });
    }

    Ok(SetupPlan {
        bin,
        uninstall: false,
        tools,
    })
}

pub fn format_setup_plan(plan: &SetupPlan) -> Vec<String> {
    let mut lines = Vec::new();
    if plan.tools.is_empty() {
        if plan.uninstall {
            lines.push("No global callbluff configurations found to remove.".to_string());
        } else {
            lines.push("No AI coding tools detected in your home directory yet.".to_string());
            lines.push(
                "Run `callbluff setup --claude` (or `--cursor`, `--antigravity`, `--codex`, `--gemini`, `--all`) to configure specific tools."
                    .to_string(),
            );
        }
        return lines;
    }

    if plan.uninstall {
        lines.push("callbluff will inspect and clean the following files:".to_string());
    } else {
        lines.push(format!(
            "callbluff ({}) will update the following AI tool configs:",
            plan.bin
        ));
    }
    lines.push(String::new());

    for tool in &plan.tools {
        lines.push(format!("  {}:", tool.name));
        for file in &tool.files {
            let verb = if plan.uninstall {
                "clean"
            } else if file.exists {
                "modify"
            } else {
                "create"
            };
            lines.push(format!(
                "    [{verb}] {} — {}",
                file.display_path, file.action
            ));
        }
    }

    lines.push(String::new());
    if plan.uninstall {
        lines.push(
            "Only callbluff entries will be removed; your other settings stay untouched."
                .to_string(),
        );
    } else {
        lines.push(
            "Existing settings in these files are preserved; only callbluff entries are added."
                .to_string(),
        );
        if plan.tools.len() > 1 {
            lines.push(
                "Tip: pass --claude, --cursor, --antigravity, --codex, or --gemini to configure a single tool."
                    .to_string(),
            );
        }
    }

    lines
}

pub fn run_setup(opts: &SetupOptions) -> Result<Vec<String>> {
    let home = match &opts.home_override {
        Some(h) => h.clone(),
        None => resolve_home_dir().context("Could not determine home directory")?,
    };
    let plan = plan_setup(opts)?;

    if opts.dry_run {
        let mut out = format_setup_plan(&plan);
        out.push(String::new());
        out.push("Dry run — no files were modified.".to_string());
        return Ok(out);
    }

    if opts.uninstall {
        return uninstall_global(&home, &plan);
    }

    if plan.tools.is_empty() {
        return Ok(format_setup_plan(&plan));
    }

    let bin = &plan.bin;
    let mut messages = Vec::new();

    for planned in &plan.tools {
        match planned.tool {
            SetupTool::Antigravity => {
                upsert_mcp_json(
                    &home.join(".gemini/config/mcp_config.json"),
                    "Antigravity",
                    bin,
                )?;
                install_antigravity_stop_hook(&home.join(".gemini/config/hooks.json"), bin)?;
                install_skill_file(
                    &home.join(".gemini/config/skills/callbluff/SKILL.md"),
                    "Antigravity global skill",
                )?;
                messages.push(
                    "✓ Antigravity detected → registered global MCP, Stop hook, and skill (~/.gemini/config/)"
                        .to_string(),
                );
            }
            SetupTool::Claude => {
                install_stop_hook_json(
                    &home.join(".claude/settings.json"),
                    "Claude Code",
                    "Stop",
                    bin,
                )?;
                messages.push(
                    "✓ Claude Code detected → added global Stop hook (~/.claude/settings.json)"
                        .to_string(),
                );
            }
            SetupTool::Cursor => {
                upsert_mcp_json(&home.join(".cursor/mcp.json"), "Cursor", bin)?;
                install_cursor_stop_hook(&home.join(".cursor/hooks.json"), bin)?;
                messages.push(
                    "✓ Cursor detected → added global MCP and stop hook (~/.cursor/)".to_string(),
                );
            }
            SetupTool::Codex => {
                install_stop_hook_json(&home.join(".codex/hooks.json"), "Codex CLI", "Stop", bin)?;
                install_codex_mcp_toml(&home.join(".codex/config.toml"), bin)?;
                messages.push(
                    "✓ Codex CLI detected → added global Stop hook and MCP (~/.codex/)".to_string(),
                );
            }
            SetupTool::Gemini => {
                install_gemini_cli_settings(&home.join(".gemini/settings.json"), bin)?;
                messages.push(
                    "✓ Gemini CLI detected → added global AfterAgent hook and MCP (~/.gemini/settings.json)"
                        .to_string(),
                );
            }
        }
    }

    messages.push(String::new());
    messages.push(format!(
        "All set! callbluff ({bin}) now protects every git project automatically."
    ));
    messages.push(
        "Tip: run `callbluff scan` inside any existing project to audit old code, or `callbluff setup --uninstall` to undo."
            .to_string(),
    );

    Ok(messages)
}

fn uninstall_global(home: &Path, plan: &SetupPlan) -> Result<Vec<String>> {
    let mut messages = Vec::new();

    for planned in &plan.tools {
        match planned.tool {
            SetupTool::Antigravity => {
                if remove_mcp_entry(&home.join(".gemini/config/mcp_config.json"))? {
                    messages.push(
                        "Removed callbluff from ~/.gemini/config/mcp_config.json".to_string(),
                    );
                }
                if remove_top_level_key(&home.join(".gemini/config/hooks.json"), "callbluff")? {
                    messages.push("Removed callbluff from ~/.gemini/config/hooks.json".to_string());
                }
                let skill_dir = home.join(".gemini/config/skills/callbluff");
                if skill_dir.exists() {
                    fs::remove_dir_all(&skill_dir)?;
                    messages.push("Removed ~/.gemini/config/skills/callbluff".to_string());
                }
            }
            SetupTool::Claude => {
                if remove_hook_array_entries(&home.join(".claude/settings.json"), "Stop")? {
                    messages.push(
                        "Removed callbluff Stop hook from ~/.claude/settings.json".to_string(),
                    );
                }
            }
            SetupTool::Cursor => {
                if remove_mcp_entry(&home.join(".cursor/mcp.json"))? {
                    messages.push("Removed callbluff from ~/.cursor/mcp.json".to_string());
                }
                if remove_hook_array_entries(&home.join(".cursor/hooks.json"), "stop")? {
                    messages
                        .push("Removed callbluff stop hook from ~/.cursor/hooks.json".to_string());
                }
            }
            SetupTool::Codex => {
                if remove_hook_array_entries(&home.join(".codex/hooks.json"), "Stop")? {
                    messages
                        .push("Removed callbluff Stop hook from ~/.codex/hooks.json".to_string());
                }
                if remove_codex_toml_block(&home.join(".codex/config.toml"))? {
                    messages.push("Removed callbluff MCP from ~/.codex/config.toml".to_string());
                }
            }
            SetupTool::Gemini => {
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
            }
        }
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
