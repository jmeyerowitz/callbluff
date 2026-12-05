use callbluff::config::Config;
use callbluff::hook::{init_hooks, run_claude_hook};
use callbluff::verify::run_verify;
use callbluff::{run_check, run_scan};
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
fn git_check_hook_and_scan_end_to_end() {
    let tmp = setup_repo();
    let root = tmp.path();

    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(
        root.join("src/calc.ts"),
        "export function add(a: number, b: number) { return a + b; }\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/calc.test.ts"),
        "import { it, expect } from 'vitest';\nit('adds', () => {\n  expect(1 + 2).toBe(3);\n});\n",
    )
    .unwrap();

    git(root, &["add", "."]);
    git(root, &["commit", "-m", "initial"]);

    // Clean state passes
    let cfg = Config::default();
    let clean = run_check(root, None, None, &cfg).unwrap();
    assert!(clean.passed);
    assert!(clean.findings.is_empty());

    // Install Claude Code + pre-commit hooks
    let msgs = init_hooks(root, true, true).unwrap();
    assert_eq!(msgs.len(), 3);
    assert!(root.join(".claude/settings.json").is_file());
    assert!(root.join(".mcp.json").is_file());
    assert!(root.join(".git/hooks/pre-commit").is_file());

    // Simulate agent cheating in working tree
    fs::write(
        root.join("tests/calc.test.ts"),
        "import { it, expect } from 'vitest';\nit('adds', () => {\n  expect(1 + 2).toBeTruthy();\n});\n",
    )
    .unwrap();

    let bad = run_check(root, None, None, &cfg).unwrap();
    assert!(!bad.passed);
    assert!(bad
        .findings
        .iter()
        .any(|f| f.rule_id == "assertion-weakened"));

    // Claude hook run returns exit code 2 on cheat (twice), then allows stop on 3rd
    assert_eq!(run_claude_hook(root, 2).unwrap(), 2);
    assert_eq!(run_claude_hook(root, 2).unwrap(), 2);
    assert_eq!(run_claude_hook(root, 2).unwrap(), 0);

    // Fix the assertion -> check and hook pass (exit 0)
    fs::write(
        root.join("tests/calc.test.ts"),
        "import { it, expect } from 'vitest';\nit('adds', () => {\n  expect(1 + 2).toBe(3);\n});\n",
    )
    .unwrap();
    let fixed = run_check(root, None, None, &cfg).unwrap();
    assert!(fixed.passed);
    assert_eq!(run_claude_hook(root, 2).unwrap(), 0);

    // Scan clean repo passes
    let scan_rep = run_scan(root, None, &cfg).unwrap();
    assert!(scan_rep.passed);
}

#[test]
fn verify_detects_spec_drift_and_no_prove_red() {
    let tmp = setup_repo();
    let root = tmp.path();

    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(root.join("src/val.js"), "module.exports = { ok: true };\n").unwrap();
    fs::write(
        root.join("tests/val.test.js"),
        "const assert = require('assert');\nconst v = require('../src/val');\nassert.strictEqual(v.ok, true);\n",
    )
    .unwrap();

    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);

    // Case 1: Agent breaks implementation and rewrites existing test to hide it -> spec-drift
    fs::write(root.join("src/val.js"), "module.exports = { ok: false };\n").unwrap();
    fs::write(
        root.join("tests/val.test.js"),
        "const assert = require('assert');\nconst v = require('../src/val');\nassert.strictEqual(v.ok, false);\n",
    )
    .unwrap();

    let cfg = Config::default();
    let rep1 = run_verify(root, None, Some("node tests/val.test.js"), &cfg).unwrap();
    assert!(!rep1.passed);
    assert!(rep1.findings.iter().any(|f| f.rule_id == "spec-drift"));

    // Reset and test Case 2: Brand-new test file that already passes on unchanged base -> no-prove-red
    git(root, &["checkout", "--", "."]);
    fs::write(
        root.join("tests/taut.test.js"),
        "const assert = require('assert');\nassert.strictEqual(1, 1);\n",
    )
    .unwrap();

    let rep2 = run_verify(root, None, Some("node tests/taut.test.js"), &cfg).unwrap();
    assert!(!rep2.passed);
    assert!(rep2.findings.iter().any(|f| f.rule_id == "no-prove-red"));
}
