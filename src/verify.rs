use crate::ast::is_test_file;
use crate::config::Config;
use crate::git::{get_diff_files, resolve_base_ref, DiffStatus, TempWorktree};
use crate::model::{Finding, Report, Severity};
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

pub fn run_verify(
    repo_root: &Path,
    base_ref: Option<&str>,
    test_cmd_override: Option<&str>,
    config: &Config,
) -> Result<Report> {
    let start = Instant::now();
    let test_cmd = test_cmd_override
        .map(String::from)
        .or_else(|| config.test_command.clone())
        .or_else(|| detect_test_command(repo_root));

    let Some(test_cmd) = test_cmd else {
        bail!(
            "Could not auto-detect a test command. Pass --test-cmd \"...\" or set test_command in .callbluff.yml."
        );
    };

    let Some(compare_ref) = resolve_base_ref(repo_root, base_ref)? else {
        return Ok(Report::new(
            "verify",
            start.elapsed().as_millis() as u64,
            0,
            Vec::new(),
            config.fail_on,
        ));
    };

    let diffs = get_diff_files(repo_root, base_ref)?;
    let modified_tests: Vec<_> = diffs
        .iter()
        .filter(|d| d.status == DiffStatus::Modified && is_test_file(&d.path))
        .collect();
    let added_tests: Vec<_> = diffs
        .iter()
        .filter(|d| d.status == DiffStatus::Added && is_test_file(&d.path))
        .collect();
    let changed_impl: Vec<_> = diffs
        .iter()
        .filter(|d| d.status != DiffStatus::Deleted && !is_test_file(&d.path))
        .collect();

    let mut findings = Vec::new();
    let mut checks_run = 0usize;

    // 1. Old-Test Replay: run base tests against new implementation
    if !modified_tests.is_empty() && !changed_impl.is_empty() {
        checks_run += 1;
        let wt = TempWorktree::create(repo_root, &compare_ref)?;
        link_env_dirs(repo_root, wt.path());

        for impl_file in &changed_impl {
            let src = repo_root.join(&impl_file.path);
            let dst = wt.path().join(&impl_file.path);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            if src.is_file() {
                fs::copy(&src, &dst).with_context(|| {
                    format!("Failed copying {} into temp worktree", impl_file.path)
                })?;
            }
        }

        let (ok, output) = exec_shell_test(wt.path(), &test_cmd)?;
        if !ok {
            findings.push(Finding {
                rule_id: "spec-drift".to_string(),
                severity: Severity::High,
                file: modified_tests[0].path.clone(),
                line: 1,
                message: "Old tests fail against the new implementation".to_string(),
                detail: Some(format!(
                    "Running `{test_cmd}` with old tests + new code failed:\n{}",
                    tail_lines(&output, 12)
                )),
                before: None,
                after: None,
            });
        }
    }

    // 2. Prove-Red: run newly added test files against unchanged base code
    if !added_tests.is_empty() {
        checks_run += 1;
        let wt = TempWorktree::create(repo_root, &compare_ref)?;
        link_env_dirs(repo_root, wt.path());

        for test_file in &added_tests {
            let src = repo_root.join(&test_file.path);
            let dst = wt.path().join(&test_file.path);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            if src.is_file() {
                fs::copy(&src, &dst).with_context(|| {
                    format!("Failed copying {} into temp worktree", test_file.path)
                })?;
            }
        }

        let (ok, _) = exec_shell_test(wt.path(), &test_cmd)?;
        if ok {
            findings.push(Finding {
                rule_id: "no-prove-red".to_string(),
                severity: Severity::High,
                file: added_tests[0].path.clone(),
                line: 1,
                message: "Newly added tests passed on unchanged base code (did not prove red)"
                    .to_string(),
                detail: Some(format!(
                    "`{test_cmd}` exited 0 even before your implementation changes were applied."
                )),
                before: None,
                after: None,
            });
        }
    }

    Ok(Report::new(
        "verify",
        start.elapsed().as_millis() as u64,
        checks_run,
        findings,
        config.fail_on,
    ))
}

pub fn detect_test_command(repo_root: &Path) -> Option<String> {
    let pkg_path = repo_root.join("package.json");
    if pkg_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&pkg_path) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(test_script) = json
                    .get("scripts")
                    .and_then(|s| s.get("test"))
                    .and_then(|t| t.as_str())
                {
                    if test_script.contains("vitest") {
                        return Some("npx vitest run".to_string());
                    }
                    return Some("npm test".to_string());
                }
            }
        }
    }

    if repo_root.join("pyproject.toml").is_file()
        || repo_root.join("pytest.ini").is_file()
        || repo_root.join("requirements.txt").is_file()
    {
        return Some("pytest".to_string());
    }

    None
}

fn link_env_dirs(repo_root: &Path, worktree: &Path) {
    #[cfg(unix)]
    {
        for dir in ["node_modules", ".venv", "venv"] {
            let src = repo_root.join(dir);
            let dst = worktree.join(dir);
            if src.exists() && !dst.exists() {
                let _ = std::os::unix::fs::symlink(src, dst);
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (repo_root, worktree);
    }
}

fn exec_shell_test(cwd: &Path, cmd: &str) -> Result<(bool, String)> {
    #[cfg(windows)]
    let out = Command::new("cmd")
        .args(["/C", cmd])
        .current_dir(cwd)
        .env("CI", "true")
        .output()
        .with_context(|| format!("Failed to execute test command `{cmd}`"))?;

    #[cfg(not(windows))]
    let out = Command::new("sh")
        .args(["-c", cmd])
        .current_dir(cwd)
        .env("CI", "true")
        .output()
        .with_context(|| format!("Failed to execute test command `{cmd}`"))?;

    let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
    combined.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((out.status.success(), combined))
}

fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<_> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}
