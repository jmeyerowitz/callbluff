use callbluff::hook::{init_harness_hooks, run_gemini_hook, HookTargets};
use callbluff::mcp::handle_message;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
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
    assert!(root.join(".agents/hooks.json").is_file());
    let agy_hooks: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".agents/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(
        agy_hooks["callbluff"]["Stop"][0]["command"],
        "callbluff hook run --antigravity"
    );
    assert!(root.join(".git/hooks/pre-commit").is_file());

    let cursor_hooks: Value =
        serde_json::from_str(&fs::read_to_string(root.join(".cursor/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(cursor_hooks["version"], 1);
    assert_eq!(
        cursor_hooks["hooks"]["stop"][0]["command"],
        "callbluff hook run --cursor"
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

fn run_hook_cli(args: &[&str], current_dir: &Path, stdin_json: &str) -> Output {
    let bin = env!("CARGO_BIN_EXE_callbluff");
    let mut child = Command::new(bin)
        .args(args)
        .current_dir(current_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn callbluff hook run");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_json.as_bytes())
        .expect("write hook stdin");
    child.wait_with_output().expect("wait hook output")
}

fn unique_sid(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{prefix}-{}-{nanos}", std::process::id())
}

fn init_git_repo_with_test(root: &Path) {
    fs::create_dir_all(root.join("tests")).unwrap();
    git(root, &["init"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test User"]);
    fs::write(
        root.join("tests/pay.test.ts"),
        "import { it, expect } from 'vitest';\nit('charges', () => {\n  expect(charge(10)).toBe(10);\n});\n",
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);
}

#[test]
fn antigravity_hook_reads_stdin_cwd_discovers_dirty_child_repos_and_guards_loops() {
    let hook_exec_dir = tempfile::tempdir().unwrap();
    let workspace_parent = tempfile::tempdir().unwrap();
    let clean_repo = workspace_parent.path().join("clean-repo");
    let dirty_repo = workspace_parent.path().join("driving-voice-assistant");

    init_git_repo_with_test(&clean_repo);
    init_git_repo_with_test(&dirty_repo);

    // Agent cheats in dirty_repo
    fs::write(
        dirty_repo.join("tests/pay.test.ts"),
        "import { it, expect } from 'vitest';\nit('charges', () => {\n  expect(charge(10)).toBeTruthy();\n});\n",
    )
    .unwrap();

    // Case A: Direct repo via stdin cwd while process runs from unrelated non-git dir
    let stdin_a = serde_json::json!({
        "conversationId": unique_sid("conv-a"),
        "cwd": dirty_repo,
        "continuationActive": false,
        "terminationReason": "NO_TOOL_CALL"
    })
    .to_string();
    let out_a = run_hook_cli(
        &["hook", "run", "--antigravity"],
        hook_exec_dir.path(),
        &stdin_a,
    );
    assert!(out_a.status.success());
    let json_a: Value = serde_json::from_slice(&out_a.stdout).unwrap();
    assert_eq!(json_a["decision"], "continue");
    assert!(json_a["reason"]
        .as_str()
        .unwrap()
        .contains("assertion-weakened"));

    // Case B: Parent workspace folder with no .git discovers dirty child repo
    let stdin_b = serde_json::json!({
        "conversationId": unique_sid("conv-b"),
        "cwd": workspace_parent.path(),
        "workspacePaths": [workspace_parent.path()],
        "continuationActive": false,
        "terminationReason": "NO_TOOL_CALL"
    })
    .to_string();
    let out_b = run_hook_cli(
        &["hook", "run", "--antigravity"],
        hook_exec_dir.path(),
        &stdin_b,
    );
    assert!(out_b.status.success());
    let json_b: Value = serde_json::from_slice(&out_b.stdout).unwrap();
    assert_eq!(json_b["decision"], "continue");
    let reason_b = json_b["reason"].as_str().unwrap();
    assert!(reason_b.contains("driving-voice-assistant"));
    assert!(reason_b.contains("assertion-weakened"));

    // Case C: continuationActive true avoids infinite loop
    let stdin_c = serde_json::json!({
        "conversationId": unique_sid("conv-c"),
        "cwd": dirty_repo,
        "continuationActive": true,
        "terminationReason": "NO_TOOL_CALL"
    })
    .to_string();
    let out_c = run_hook_cli(
        &["hook", "run", "--antigravity"],
        hook_exec_dir.path(),
        &stdin_c,
    );
    assert!(out_c.status.success());
    assert_eq!(String::from_utf8_lossy(&out_c.stdout).trim(), "{}");

    // Case D: USER_CANCELED allows stop without checking
    let stdin_d = serde_json::json!({
        "conversationId": unique_sid("conv-d"),
        "cwd": dirty_repo,
        "continuationActive": false,
        "terminationReason": "USER_CANCELED"
    })
    .to_string();
    let out_d = run_hook_cli(
        &["hook", "run", "--antigravity"],
        hook_exec_dir.path(),
        &stdin_d,
    );
    assert!(out_d.status.success());
    assert_eq!(String::from_utf8_lossy(&out_d.stdout).trim(), "{}");

    // Case E: Standard Claude/Cursor hook respects stdin cwd when invoked from non-git dir
    let stdin_e = serde_json::json!({
        "session_id": unique_sid("sess-e"),
        "cwd": dirty_repo
    })
    .to_string();
    let out_e = run_hook_cli(&["hook", "run"], hook_exec_dir.path(), &stdin_e);
    assert_eq!(out_e.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out_e.stderr).contains("assertion-weakened"));
}

#[test]
fn cursor_and_stop_hook_active_guards_work_end_to_end() {
    let hook_exec_dir = tempfile::tempdir().unwrap();
    let workspace_parent = tempfile::tempdir().unwrap();
    let dirty_repo = workspace_parent.path().join("dirty-app");
    init_git_repo_with_test(&dirty_repo);

    fs::write(
        dirty_repo.join("tests/pay.test.ts"),
        "import { it, expect } from 'vitest';\nit('charges', () => {\n  expect(charge(10)).toBeTruthy();\n});\n",
    )
    .unwrap();

    // 1. Cursor direct repo via workspace_roots
    let cursor_direct = serde_json::json!({
        "conversation_id": unique_sid("cur-1"),
        "workspace_roots": [dirty_repo],
        "status": "completed",
        "loop_count": 0
    })
    .to_string();
    let out_1 = run_hook_cli(
        &["hook", "run", "--cursor"],
        hook_exec_dir.path(),
        &cursor_direct,
    );
    assert!(out_1.status.success());
    let json_1: Value = serde_json::from_slice(&out_1.stdout).unwrap();
    assert!(json_1["followup_message"]
        .as_str()
        .unwrap()
        .contains("assertion-weakened"));

    // 2. Cursor parent folder discovers dirty child repo
    let cursor_parent = serde_json::json!({
        "conversation_id": unique_sid("cur-2"),
        "workspace_roots": [workspace_parent.path()],
        "status": "completed",
        "loop_count": 0
    })
    .to_string();
    let out_2 = run_hook_cli(
        &["hook", "run", "--cursor"],
        hook_exec_dir.path(),
        &cursor_parent,
    );
    assert!(out_2.status.success());
    let json_2: Value = serde_json::from_slice(&out_2.stdout).unwrap();
    let msg_2 = json_2["followup_message"].as_str().unwrap();
    assert!(msg_2.contains("dirty-app"));
    assert!(msg_2.contains("assertion-weakened"));

    // 3. Cursor loop_count >= max_blocks allows stop
    let cursor_loop = serde_json::json!({
        "conversation_id": unique_sid("cur-3"),
        "workspace_roots": [dirty_repo],
        "status": "completed",
        "loop_count": 2
    })
    .to_string();
    let out_3 = run_hook_cli(
        &["hook", "run", "--cursor"],
        hook_exec_dir.path(),
        &cursor_loop,
    );
    assert!(out_3.status.success());
    assert_eq!(String::from_utf8_lossy(&out_3.stdout).trim(), "{}");

    // 4. Cursor aborted status allows stop
    let cursor_abort = serde_json::json!({
        "conversation_id": unique_sid("cur-4"),
        "workspace_roots": [dirty_repo],
        "status": "aborted",
        "loop_count": 0
    })
    .to_string();
    let out_4 = run_hook_cli(
        &["hook", "run", "--cursor"],
        hook_exec_dir.path(),
        &cursor_abort,
    );
    assert!(out_4.status.success());
    assert_eq!(String::from_utf8_lossy(&out_4.stdout).trim(), "{}");

    // 5. Claude/Codex stop_hook_active allows stop cleanly
    let claude_active = serde_json::json!({
        "session_id": "sess-active",
        "cwd": dirty_repo,
        "stop_hook_active": true
    })
    .to_string();
    let out_5 = run_hook_cli(&["hook", "run"], hook_exec_dir.path(), &claude_active);
    assert!(out_5.status.success());

    // 6. Gemini stop_hook_active returns {} cleanly
    let gemini_active = serde_json::json!({
        "session_id": "gem-active",
        "cwd": dirty_repo,
        "stop_hook_active": true
    })
    .to_string();
    let out_6 = run_hook_cli(
        &["hook", "run", "--gemini"],
        hook_exec_dir.path(),
        &gemini_active,
    );
    assert!(out_6.status.success());
    assert_eq!(String::from_utf8_lossy(&out_6.stdout).trim(), "{}");
}
