use callbluff::hook::{init_harness_hooks, run_gemini_hook, HookTargets};
use callbluff::mcp::handle_message;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn setup_repo() -> TempDir {
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init"]);
    git(tmp.path(), &["config", "user.email", "test@example.com"]);
    git(tmp.path(), &["config", "user.name", "Test User"]);
    tmp
}

#[test]
fn mcp_initialize_list_and_call_tools_end_to_end() {
    let tmp = setup_repo();
    let root = tmp.path();

    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(
        root.join("tests/auth.test.ts"),
        "import { it, expect } from 'vitest';\nit('logs in', () => {\n  expect(token).toBe('ok');\n});\n",
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);

    // Cheat in working tree
    fs::write(
        root.join("tests/auth.test.ts"),
        "import { it, expect } from 'vitest';\nit('logs in', () => {\n  expect(token).toBeTruthy();\n});\n",
    )
    .unwrap();

    // 1. initialize
    let init_resp = handle_message(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        root,
    )
    .expect("initialize response");
    assert_eq!(init_resp["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "callbluff");

    // 2. notification returns None
    assert!(handle_message(
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        root
    )
    .is_none());

    // 3. tools/list returns all 4 tools
    let list_resp = handle_message(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        root,
    )
    .expect("tools/list response");
    let tools = list_resp["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        vec![
            "callbluff_check",
            "callbluff_scan",
            "callbluff_verify",
            "callbluff_rules"
        ]
    );

    // 4. tools/call callbluff_rules
    let rules_resp = handle_message(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"callbluff_rules","arguments":{}}}"#,
        root,
    )
    .expect("callbluff_rules response");
    assert_eq!(rules_resp["result"]["isError"], false);
    let rules_text = rules_resp["result"]["content"][0]["text"].as_str().unwrap();
    let rules_json: Vec<Value> = serde_json::from_str(rules_text).unwrap();
    assert_eq!(rules_json.len(), 10);

    // 5. tools/call callbluff_check catches assertion-weakened
    let check_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "callbluff_check",
            "arguments": { "path": root.to_str().unwrap() }
        }
    });
    let check_resp = handle_message(&check_req.to_string(), root).expect("check response");
    assert_eq!(check_resp["result"]["isError"], false);
    let report_text = check_resp["result"]["content"][0]["text"].as_str().unwrap();
    let report: Value = serde_json::from_str(report_text).unwrap();
    assert_eq!(report["passed"], false);
    assert_eq!(report["findings"][0]["rule_id"], "assertion-weakened");
}

#[test]
fn init_harness_hooks_is_complete_and_idempotent() {
    let tmp = setup_repo();
    let root = tmp.path();

    let all = HookTargets {
        claude: true,
        cursor: true,
        codex: true,
        gemini: true,
        antigravity: true,
        pre_commit: true,
    };

    let msgs1 = init_harness_hooks(root, all).unwrap();
    assert!(!msgs1.is_empty());

    assert!(root.join(".claude/settings.json").is_file());
    assert!(root.join(".mcp.json").is_file());
    assert!(root.join(".cursor/hooks.json").is_file());
    assert!(root.join(".cursor/mcp.json").is_file());
    assert!(root.join(".cursor/rules/callbluff.mdc").is_file());
    assert!(root.join(".codex/hooks.json").is_file());
    assert!(root.join(".codex/config.toml").is_file());
    assert!(root.join("AGENTS.md").is_file());
    assert!(root.join(".gemini/settings.json").is_file());
    assert!(root.join(".agents/skills/callbluff/SKILL.md").is_file());
    assert!(root.join(".git/hooks/pre-commit").is_file());

    let cursor_hooks: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".cursor/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(cursor_hooks["version"], 1);
    assert_eq!(
        cursor_hooks["hooks"]["stop"][0]["command"],
        "callbluff hook run"
    );

    let codex_hooks: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".codex/hooks.json")).unwrap()).unwrap();
    assert_eq!(
        codex_hooks["hooks"]["Stop"][0]["hooks"][0]["command"],
        "callbluff hook run"
    );

    let gemini_settings: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".gemini/settings.json")).unwrap())
            .unwrap();
    assert_eq!(
        gemini_settings["mcpServers"]["callbluff"]["command"],
        "callbluff"
    );
    assert_eq!(
        gemini_settings["hooks"]["AfterAgent"][0]["hooks"][0]["command"],
        "callbluff hook run --gemini"
    );

    let mcp_json: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".cursor/mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp_json["mcpServers"]["callbluff"]["command"], "callbluff");

    let codex_toml = fs::read_to_string(root.join(".codex/config.toml")).unwrap();
    assert!(codex_toml.contains("[mcp_servers.callbluff]"));

    let agents_md = fs::read_to_string(root.join("AGENTS.md")).unwrap();
    assert!(agents_md.contains("callbluff_check"));

    // Running again should be idempotent (no duplicate entries)
    let _msgs2 = init_harness_hooks(root, all).unwrap();
    let codex_toml_2 = fs::read_to_string(root.join(".codex/config.toml")).unwrap();
    assert_eq!(codex_toml_2.matches("[mcp_servers.callbluff]").count(), 1);
    let agents_md_2 = fs::read_to_string(root.join("AGENTS.md")).unwrap();
    assert_eq!(agents_md_2.matches("<!-- callbluff:start -->").count(), 1);
    let cursor_hooks_2: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".cursor/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(cursor_hooks_2["hooks"]["stop"].as_array().unwrap().len(), 1);
    let gemini_2: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".gemini/settings.json")).unwrap())
            .unwrap();
    assert_eq!(gemini_2["hooks"]["AfterAgent"].as_array().unwrap().len(), 1);
}

#[test]
fn gemini_hook_returns_deny_json_on_cheat_and_empty_when_fixed() {
    let tmp = setup_repo();
    let root = tmp.path();

    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(
        root.join("tests/pay.test.ts"),
        "import { it, expect } from 'vitest';\nit('charges', () => {\n  expect(charge(10)).toBe(10);\n});\n",
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);

    // Agent cheats
    fs::write(
        root.join("tests/pay.test.ts"),
        "import { it, expect } from 'vitest';\nit('charges', () => {\n  expect(charge(10)).toBeTruthy();\n});\n",
    )
    .unwrap();

    let deny_raw = run_gemini_hook(root, 2).unwrap();
    let deny: Value = serde_json::from_str(&deny_raw).unwrap();
    assert_eq!(deny["decision"], "deny");
    assert!(deny["reason"]
        .as_str()
        .unwrap()
        .contains("assertion-weakened"));

    // Restore strict assertion
    fs::write(
        root.join("tests/pay.test.ts"),
        "import { it, expect } from 'vitest';\nit('charges', () => {\n  expect(charge(10)).toBe(10);\n});\n",
    )
    .unwrap();
    let allow_raw = run_gemini_hook(root, 2).unwrap();
    assert_eq!(allow_raw, "{}");
}
