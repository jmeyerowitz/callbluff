use callbluff::setup::{run_setup, SetupOptions};
use serde_json::Value;
use std::fs;
use std::process::Command;

#[test]
fn global_setup_detects_tools_preserves_existing_configs_and_uninstalls_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();

    // Seed pre-existing tool directories & configs to verify non-destructive merging
    fs::create_dir_all(home.join(".gemini/config")).unwrap();
    fs::write(
        home.join(".gemini/config/mcp_config.json"),
        r#"{"mcpServers":{"existing-tool":{"command":"node","args":["server.js"]}}}"#,
    )
    .unwrap();
    fs::write(
        home.join(".gemini/settings.json"),
        r#"{"theme":"dark","mcpServers":{"other":{"command":"other"}}}"#,
    )
    .unwrap();

    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::write(home.join(".claude/settings.json"), r#"{"model":"sonnet"}"#).unwrap();

    fs::create_dir_all(home.join(".cursor")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::write(home.join(".codex/config.toml"), "model = \"gpt-5\"\n").unwrap();

    let opts = SetupOptions {
        home_override: Some(home.to_path_buf()),
        bin_override: Some("/opt/homebrew/bin/callbluff".to_string()),
        ..Default::default()
    };

    let msgs = run_setup(&opts).unwrap();
    assert!(msgs.iter().any(|m| m.contains("Antigravity detected")));
    assert!(msgs.iter().any(|m| m.contains("Claude Code detected")));
    assert!(msgs.iter().any(|m| m.contains("Cursor detected")));
    assert!(msgs.iter().any(|m| m.contains("Codex CLI detected")));
    assert!(msgs.iter().any(|m| m.contains("Gemini CLI detected")));

    // Antigravity MCP preserved existing tool & added callbluff with resolved path
    let agy_mcp: Value = serde_json::from_str(
        &fs::read_to_string(home.join(".gemini/config/mcp_config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(agy_mcp["mcpServers"]["existing-tool"]["command"], "node");
    assert_eq!(
        agy_mcp["mcpServers"]["callbluff"]["command"],
        "/opt/homebrew/bin/callbluff"
    );
    let agy_hooks: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".gemini/config/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(
        agy_hooks["callbluff"]["Stop"][0]["command"],
        "/opt/homebrew/bin/callbluff hook run --antigravity"
    );
    assert!(home
        .join(".gemini/config/skills/callbluff/SKILL.md")
        .is_file());

    // Claude Code preserved model setting & added Stop hook
    let claude_cfg: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".claude/settings.json")).unwrap())
            .unwrap();
    assert_eq!(claude_cfg["model"], "sonnet");
    assert_eq!(
        claude_cfg["hooks"]["Stop"][0]["hooks"][0]["command"],
        "/opt/homebrew/bin/callbluff hook run"
    );

    // Cursor, Codex, Gemini CLI created cleanly
    assert!(home.join(".cursor/mcp.json").is_file());
    let cursor_hooks: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".cursor/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(
        cursor_hooks["hooks"]["stop"][0]["command"],
        "/opt/homebrew/bin/callbluff hook run --cursor"
    );
    assert!(home.join(".codex/hooks.json").is_file());
    let codex_toml = fs::read_to_string(home.join(".codex/config.toml")).unwrap();
    assert!(codex_toml.contains("model = \"gpt-5\""));
    assert!(codex_toml.contains("[mcp_servers.callbluff]"));

    let gemini_cfg: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".gemini/settings.json")).unwrap())
            .unwrap();
    assert_eq!(gemini_cfg["theme"], "dark");
    assert_eq!(gemini_cfg["mcpServers"]["other"]["command"], "other");
    assert_eq!(
        gemini_cfg["hooks"]["AfterAgent"][0]["hooks"][0]["command"],
        "/opt/homebrew/bin/callbluff hook run --gemini"
    );

    // Idempotent second run
    let _ = run_setup(&opts).unwrap();
    let codex_toml_2 = fs::read_to_string(home.join(".codex/config.toml")).unwrap();
    assert_eq!(codex_toml_2.matches("[mcp_servers.callbluff]").count(), 1);

    // Uninstall removes only callbluff entries and leaves existing configs untouched
    let uninstall_msgs = run_setup(&SetupOptions {
        uninstall: true,
        home_override: Some(home.to_path_buf()),
        ..Default::default()
    })
    .unwrap();
    assert!(uninstall_msgs.len() >= 5);

    let agy_mcp_after: Value = serde_json::from_str(
        &fs::read_to_string(home.join(".gemini/config/mcp_config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        agy_mcp_after["mcpServers"]["existing-tool"]["command"],
        "node"
    );
    assert!(agy_mcp_after["mcpServers"].get("callbluff").is_none());
    assert!(!home.join(".gemini/config/skills/callbluff").exists());

    let claude_after: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".claude/settings.json")).unwrap())
            .unwrap();
    assert_eq!(claude_after["model"], "sonnet");
    assert_eq!(claude_after["hooks"]["Stop"].as_array().unwrap().len(), 0);

    let codex_after = fs::read_to_string(home.join(".codex/config.toml")).unwrap();
    assert!(codex_after.contains("model = \"gpt-5\""));
    assert!(!codex_after.contains("callbluff"));
}

#[test]
fn global_hook_run_exits_cleanly_in_non_git_directory() {
    let non_git = tempfile::tempdir().unwrap();
    let bin = env!("CARGO_BIN_EXE_callbluff");

    let out = Command::new(bin)
        .args(["hook", "run"])
        .current_dir(non_git.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "hook run failed in non-git dir");

    let out_gemini = Command::new(bin)
        .args(["hook", "run", "--gemini"])
        .current_dir(non_git.path())
        .output()
        .unwrap();
    assert!(out_gemini.status.success());
    assert_eq!(String::from_utf8_lossy(&out_gemini.stdout).trim(), "{}");

    let out_antigravity = Command::new(bin)
        .args(["hook", "run", "--antigravity"])
        .current_dir(non_git.path())
        .output()
        .unwrap();
    assert!(out_antigravity.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out_antigravity.stdout).trim(),
        "{}"
    );

    let out_cursor = Command::new(bin)
        .args(["hook", "run", "--cursor"])
        .current_dir(non_git.path())
        .output()
        .unwrap();
    assert!(out_cursor.status.success());
    assert_eq!(String::from_utf8_lossy(&out_cursor.stdout).trim(), "{}");
}

#[test]
fn setup_upgrades_legacy_antigravity_and_cursor_hook_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();

    fs::create_dir_all(home.join(".gemini/config")).unwrap();
    fs::write(
        home.join(".gemini/config/hooks.json"),
        r#"{
  "callbluff": {
    "Stop": [
      {
        "type": "command",
        "command": "/opt/homebrew/bin/callbluff hook run"
      }
    ]
  }
}"#,
    )
    .unwrap();

    fs::create_dir_all(home.join(".cursor")).unwrap();
    fs::write(
        home.join(".cursor/hooks.json"),
        r#"{
  "version": 1,
  "hooks": {
    "stop": [
      {
        "command": "/opt/homebrew/bin/callbluff hook run"
      }
    ]
  }
}"#,
    )
    .unwrap();

    run_setup(&SetupOptions {
        home_override: Some(home.to_path_buf()),
        bin_override: Some("/opt/homebrew/bin/callbluff".to_string()),
        ..Default::default()
    })
    .unwrap();

    let updated_agy: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".gemini/config/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(
        updated_agy["callbluff"]["Stop"][0]["command"],
        "/opt/homebrew/bin/callbluff hook run --antigravity"
    );

    let updated_cursor: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".cursor/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(
        updated_cursor["hooks"]["stop"][0]["command"],
        "/opt/homebrew/bin/callbluff hook run --cursor"
    );
}

#[test]
fn setup_dry_run_previews_exact_files_without_modifying_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();

    fs::create_dir_all(home.join(".claude")).unwrap();
    let original_claude = r#"{"model":"sonnet"}"#;
    fs::write(home.join(".claude/settings.json"), original_claude).unwrap();
    fs::create_dir_all(home.join(".cursor")).unwrap();

    let msgs = run_setup(&SetupOptions {
        dry_run: true,
        home_override: Some(home.to_path_buf()),
        bin_override: Some("/opt/homebrew/bin/callbluff".to_string()),
        ..Default::default()
    })
    .unwrap();
    let joined = msgs.join("\n");
    assert!(joined.contains("[modify] ~/.claude/settings.json"));
    assert!(joined.contains("[create] ~/.cursor/mcp.json"));
    assert!(joined.contains("Dry run — no files were modified."));

    // Disk must remain completely untouched
    assert_eq!(
        fs::read_to_string(home.join(".claude/settings.json")).unwrap(),
        original_claude
    );
    assert!(!home.join(".cursor/mcp.json").exists());
    assert!(!home.join(".cursor/hooks.json").exists());
}

#[test]
fn setup_single_tool_flag_only_touches_selected_tool() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();

    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".cursor")).unwrap();
    fs::create_dir_all(home.join(".gemini/config")).unwrap();

    let msgs = run_setup(&SetupOptions {
        claude: true,
        home_override: Some(home.to_path_buf()),
        bin_override: Some("/opt/homebrew/bin/callbluff".to_string()),
        ..Default::default()
    })
    .unwrap();
    let joined = msgs.join("\n");
    assert!(joined.contains("Claude Code detected"));
    assert!(!joined.contains("Cursor detected"));
    assert!(!joined.contains("Antigravity detected"));

    assert!(home.join(".claude/settings.json").is_file());
    assert!(!home.join(".cursor/mcp.json").exists());
    assert!(!home.join(".cursor/hooks.json").exists());
    assert!(!home.join(".gemini/config/hooks.json").exists());

    // Scoped uninstall only removes Claude Code
    let uninstall_msgs = run_setup(&SetupOptions {
        uninstall: true,
        claude: true,
        home_override: Some(home.to_path_buf()),
        ..Default::default()
    })
    .unwrap();
    assert!(uninstall_msgs
        .iter()
        .any(|m| m.contains("~/.claude/settings.json")));
}
