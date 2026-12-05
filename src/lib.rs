pub mod ast;
pub mod config;
pub mod git;
pub mod hook;
pub mod mcp;
pub mod model;
pub mod reporter;
pub mod rules;
pub mod setup;
pub mod verify;

use crate::ast::detect_language;
use crate::config::Config;
use crate::git::get_diff_files;
use crate::model::{Language, Report, Severity};
use crate::rules::{evaluate_diff, evaluate_scan_file, sort_findings};
use anyhow::Result;
use ignore::WalkBuilder;
use std::fs;
use std::path::Path;
use std::time::Instant;

pub fn run_check(
    repo_root: &Path,
    base_ref: Option<&str>,
    fail_on_override: Option<Severity>,
    config: &Config,
) -> Result<Report> {
    let start = Instant::now();
    let diffs = get_diff_files(repo_root, base_ref)?;
    let (findings, analyzed) = evaluate_diff(&diffs, config);
    let fail_on = fail_on_override.unwrap_or(config.fail_on);
    Ok(Report::new(
        "check",
        start.elapsed().as_millis() as u64,
        analyzed,
        findings,
        fail_on,
    ))
}

pub fn run_scan(
    target_dir: &Path,
    fail_on_override: Option<Severity>,
    config: &Config,
) -> Result<Report> {
    let start = Instant::now();
    let mut findings = Vec::new();
    let mut analyzed = 0usize;

    let walker = WalkBuilder::new(target_dir)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .build();

    for entry in walker.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let rel = path
            .strip_prefix(target_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");

        let lang = detect_language(&rel);
        if lang == Language::Other {
            continue;
        }

        let Ok(source) = fs::read_to_string(path) else {
            continue;
        };

        if evaluate_scan_file(&rel, lang, &source, config, &mut findings) {
            analyzed += 1;
        }
    }

    sort_findings(&mut findings);
    let fail_on = fail_on_override.unwrap_or(config.fail_on);
    Ok(Report::new(
        "scan",
        start.elapsed().as_millis() as u64,
        analyzed,
        findings,
        fail_on,
    ))
}
