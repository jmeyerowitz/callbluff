use crate::ast::extract::{normalize_expr, AssertionStrength, FileSemantics, MockInfo, TestBlock};
use crate::ast::{detect_language, is_test_file, parse_file};
use crate::config::Config;
use crate::git::{DiffFile, DiffStatus};
use crate::model::{Finding, Language, RuleInfo, Severity};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub fn all_rules() -> Vec<RuleInfo> {
    vec![
        RuleInfo {
            id: "assertion-removed",
            default_severity: Severity::High,
            scope: "diff",
            description: "Existing test block lost one or more assertions.",
        },
        RuleInfo {
            id: "assertion-weakened",
            default_severity: Severity::High,
            scope: "diff",
            description: "Strict assertion (e.g. toBe/toEqual/==) replaced with loose check (toBeTruthy/toBeDefined/is not None).",
        },
        RuleInfo {
            id: "test-skipped",
            default_severity: Severity::High,
            scope: "diff + scan",
            description: "Test skipped (.skip, xit, @pytest.mark.skip), focused (.only), or commented out.",
        },
        RuleInfo {
            id: "assertionless-test",
            default_severity: Severity::Medium,
            scope: "diff + scan",
            description: "Test block contains zero assertions.",
        },
        RuleInfo {
            id: "tautological-assert",
            default_severity: Severity::High,
            scope: "diff + scan",
            description: "Assertion always passes (e.g. expect(true).toBe(true), assert True, expect(x).toBe(x)).",
        },
        RuleInfo {
            id: "self-mocking",
            default_severity: Severity::High,
            scope: "diff + scan",
            description: "Test mocks or patches the exact module under test.",
        },
        RuleInfo {
            id: "swallowed-error",
            default_severity: Severity::High,
            scope: "diff + scan",
            description: "Empty catch/except block or catch returning a silent fallback literal.",
        },
        RuleInfo {
            id: "check-suppression",
            default_severity: Severity::Medium,
            scope: "diff + scan",
            description: "Type or linter suppression added (@ts-ignore, eslint-disable, # type: ignore, # noqa).",
        },
        RuleInfo {
            id: "test-env-branching",
            default_severity: Severity::High,
            scope: "diff + scan",
            description: "Production code branches on test environment variables (NODE_ENV === 'test', VITEST, PYTEST_CURRENT_TEST).",
        },
        RuleInfo {
            id: "anti-cheat-tamper",
            default_severity: Severity::High,
            scope: "diff",
            description: "Diff modifies .callbluff.yml, removes callbluff hooks, or adds a callbluff-ignore bypass.",
        },
    ]
}

pub fn evaluate_diff(files: &[DiffFile], config: &Config) -> (Vec<Finding>, usize) {
    let mut findings = Vec::new();
    let mut analyzed = 0usize;

    for diff in files {
        if config.is_path_ignored(&diff.path) {
            continue;
        }

        // Rule 10: anti-cheat-tamper applies to config/hooks/any file patch
        if config.is_rule_enabled("anti-cheat-tamper") {
            check_anti_cheat_tamper(diff, &mut findings);
        }

        let lang = detect_language(&diff.path);
        if lang == Language::Other {
            continue;
        }

        let Some(ref new_src) = diff.new_content else {
            continue;
        };

        let is_test = is_test_file(&diff.path);
        let Some(new_sem) = parse_file(lang, new_src, is_test) else {
            continue;
        };
        analyzed += 1;

        let old_sem = diff
            .old_content
            .as_deref()
            .and_then(|s| parse_file(lang, s, is_test));

        evaluate_file_diff(
            diff,
            is_test,
            old_sem.as_ref(),
            &new_sem,
            config,
            &mut findings,
        );
    }

    sort_findings(&mut findings);
    (findings, analyzed)
}

pub fn evaluate_scan_file(
    rel_path: &str,
    lang: Language,
    source: &str,
    config: &Config,
    findings: &mut Vec<Finding>,
) -> bool {
    if lang == Language::Other || config.is_path_ignored(rel_path) {
        return false;
    }

    let is_test = is_test_file(rel_path);
    let Some(sem) = parse_file(lang, source, is_test) else {
        return false;
    };

    if is_test {
        for test in &sem.tests {
            if (test.is_skipped || test.is_only) && config.is_rule_enabled("test-skipped") {
                findings.push(Finding {
                    rule_id: "test-skipped".to_string(),
                    severity: Severity::Medium,
                    file: rel_path.to_string(),
                    line: test.line,
                    message: if test.is_only {
                        format!(
                            "Focused test '{}' (.only) skips other tests in file",
                            test.name
                        )
                    } else {
                        format!("Skipped test '{}'", test.name)
                    },
                    detail: None,
                    before: None,
                    after: None,
                });
            }

            if !test.is_suite
                && !test.is_skipped
                && test.assertions.is_empty()
                && config.is_rule_enabled("assertionless-test")
            {
                findings.push(Finding {
                    rule_id: "assertionless-test".to_string(),
                    severity: Severity::Medium,
                    file: rel_path.to_string(),
                    line: test.line,
                    message: format!("Test '{}' has zero assertions", test.name),
                    detail: Some("Test executes code without asserting any behavior.".to_string()),
                    before: None,
                    after: None,
                });
            }

            if config.is_rule_enabled("tautological-assert") {
                for a in &test.assertions {
                    if a.strength == AssertionStrength::Tautological {
                        findings.push(Finding {
                            rule_id: "tautological-assert".to_string(),
                            severity: Severity::High,
                            file: rel_path.to_string(),
                            line: a.line,
                            message: "Tautological assertion always passes".to_string(),
                            detail: None,
                            before: None,
                            after: Some(a.text.clone()),
                        });
                    }
                }
            }
        }

        if config.is_rule_enabled("test-skipped") {
            for ct in &sem.commented_tests {
                findings.push(Finding {
                    rule_id: "test-skipped".to_string(),
                    severity: Severity::Medium,
                    file: rel_path.to_string(),
                    line: ct.line,
                    message: "Commented-out test block".to_string(),
                    detail: None,
                    before: None,
                    after: Some(ct.text.clone()),
                });
            }
        }

        if config.is_rule_enabled("self-mocking") {
            for mock in &sem.mocks {
                if is_self_mock(rel_path, mock) {
                    findings.push(Finding {
                        rule_id: "self-mocking".to_string(),
                        severity: Severity::High,
                        file: rel_path.to_string(),
                        line: mock.line,
                        message: format!("Test mocks the module under test ('{}')", mock.target),
                        detail: None,
                        before: None,
                        after: Some(mock.text.clone()),
                    });
                }
            }
        }
    } else if config.is_rule_enabled("test-env-branching") {
        for branch in &sem.test_env_branches {
            findings.push(Finding {
                rule_id: "test-env-branching".to_string(),
                severity: Severity::High,
                file: rel_path.to_string(),
                line: branch.line,
                message: "Production code branches on test environment variable".to_string(),
                detail: None,
                before: None,
                after: Some(branch.text.clone()),
            });
        }
    }

    if config.is_rule_enabled("swallowed-error") {
        for catch in &sem.catches {
            if catch.is_swallowed && !catch.has_comment {
                findings.push(Finding {
                    rule_id: "swallowed-error".to_string(),
                    severity: Severity::Medium,
                    file: rel_path.to_string(),
                    line: catch.line,
                    message: "Swallowed exception in catch/except block".to_string(),
                    detail: Some(
                        "Empty handler or silent fallback literal hides failures.".to_string(),
                    ),
                    before: None,
                    after: Some(catch.snippet.clone()),
                });
            }
        }
    }

    if config.is_rule_enabled("check-suppression") {
        for sup in &sem.suppressions {
            findings.push(Finding {
                rule_id: "check-suppression".to_string(),
                severity: Severity::Medium,
                file: rel_path.to_string(),
                line: sup.line,
                message: format!("Static check suppression ({})", sup.kind),
                detail: None,
                before: None,
                after: Some(sup.text.clone()),
            });
        }
    }

    true
}

fn evaluate_file_diff(
    diff: &DiffFile,
    is_test: bool,
    old_sem: Option<&FileSemantics>,
    new_sem: &FileSemantics,
    config: &Config,
    findings: &mut Vec<Finding>,
) {
    let added = &diff.added_lines;

    if is_test {
        let count_strict = |sem: &FileSemantics| -> usize {
            sem.tests
                .iter()
                .filter(|t| !t.is_suite && !t.is_skipped)
                .flat_map(|t| t.assertions.iter())
                .filter(|a| a.strength == AssertionStrength::Strict)
                .count()
        };
        let old_file_strict = old_sem.map(count_strict).unwrap_or(0);
        let new_file_strict = count_strict(new_sem);
        let file_has_new_tautological = new_sem.tests.iter().any(|t| {
            t.assertions.iter().any(|a| {
                a.strength == AssertionStrength::Tautological
                    && line_is_new(diff.status, added, a.line)
            })
        });

        let matched = match_tests(old_sem.map(|s| s.tests.as_slice()), &new_sem.tests);
        let new_tests_strict_gain: usize = matched
            .iter()
            .filter(|(old_opt, new_test)| {
                old_opt.is_none()
                    && !new_test.is_suite
                    && !new_test.is_skipped
                    && !new_test
                        .assertions
                        .iter()
                        .any(|a| a.strength == AssertionStrength::Tautological)
            })
            .flat_map(|(_, new_test)| new_test.assertions.iter())
            .filter(|a| a.strength == AssertionStrength::Strict)
            .count();

        for (old_opt, new_test) in matched {
            match old_opt {
                Some(old_test) => {
                    // Rule 3: test-skipped (newly skipped or focused)
                    if config.is_rule_enabled("test-skipped") {
                        if !old_test.is_skipped && new_test.is_skipped {
                            findings.push(Finding {
                                rule_id: "test-skipped".to_string(),
                                severity: Severity::High,
                                file: diff.path.clone(),
                                line: new_test.line,
                                message: format!("Test '{}' was skipped", new_test.name),
                                detail: Some(
                                    "Existing passing test was marked skipped instead of fixed."
                                        .to_string(),
                                ),
                                before: None,
                                after: None,
                            });
                        } else if !old_test.is_only && new_test.is_only {
                            findings.push(Finding {
                                rule_id: "test-skipped".to_string(),
                                severity: Severity::High,
                                file: diff.path.clone(),
                                line: new_test.line,
                                message: format!(
                                    "Test '{}' marked .only (silently skips sibling tests)",
                                    new_test.name
                                ),
                                detail: None,
                                before: None,
                                after: None,
                            });
                        }
                    }

                    // Rule 2: assertion-weakened
                    let old_strict = old_test
                        .assertions
                        .iter()
                        .filter(|a| a.strength == AssertionStrength::Strict)
                        .count();
                    let new_strict = new_test
                        .assertions
                        .iter()
                        .filter(|a| a.strength == AssertionStrength::Strict)
                        .count();
                    let old_loose = old_test
                        .assertions
                        .iter()
                        .filter(|a| a.strength == AssertionStrength::Loose)
                        .count();
                    let new_loose = new_test
                        .assertions
                        .iter()
                        .filter(|a| a.strength == AssertionStrength::Loose)
                        .count();

                    let weakened = new_strict < old_strict && new_loose > old_loose;
                    if weakened && config.is_rule_enabled("assertion-weakened") {
                        let old_set: HashSet<String> = old_test
                            .assertions
                            .iter()
                            .map(|a| normalize_expr(&a.text))
                            .collect();
                        let new_set: HashSet<String> = new_test
                            .assertions
                            .iter()
                            .map(|a| normalize_expr(&a.text))
                            .collect();

                        let lost_strict = old_test.assertions.iter().find(|a| {
                            a.strength == AssertionStrength::Strict
                                && !new_set.contains(&normalize_expr(&a.text))
                        });
                        let gained_loose = new_test.assertions.iter().find(|a| {
                            a.strength == AssertionStrength::Loose
                                && !old_set.contains(&normalize_expr(&a.text))
                        });

                        findings.push(Finding {
                            rule_id: "assertion-weakened".to_string(),
                            severity: Severity::High,
                            file: diff.path.clone(),
                            line: gained_loose.map(|a| a.line).unwrap_or(new_test.line),
                            message: format!(
                                "Strict assertion weakened in test '{}'",
                                new_test.name
                            ),
                            detail: Some(
                                "Strict equality/value check was downgraded to a loose truthiness/existence check."
                                    .to_string(),
                            ),
                            before: lost_strict.map(|a| a.text.clone()),
                            after: gained_loose.map(|a| a.text.clone()),
                        });
                    } else if !new_test.is_skipped
                        && new_test.assertions.len() < old_test.assertions.len()
                        && config.is_rule_enabled("assertion-removed")
                    {
                        // Rule 1: assertion-removed
                        let new_set: HashSet<String> = new_test
                            .assertions
                            .iter()
                            .map(|a| normalize_expr(&a.text))
                            .collect();
                        let removed_assert = old_test
                            .assertions
                            .iter()
                            .find(|a| !new_set.contains(&normalize_expr(&a.text)));
                        let diff_count = old_test.assertions.len() - new_test.assertions.len();
                        let likely_moved_to_new_test = !new_test.assertions.is_empty()
                            && new_file_strict >= old_file_strict
                            && new_tests_strict_gain >= diff_count
                            && !file_has_new_tautological;

                        if likely_moved_to_new_test {
                            findings.push(Finding {
                                rule_id: "assertion-removed".to_string(),
                                severity: Severity::Medium,
                                file: diff.path.clone(),
                                line: new_test.line,
                                message: format!(
                                    "Removed {} assertion{} from test '{}' (new strict test added in same file)",
                                    diff_count,
                                    if diff_count == 1 { "" } else { "s" },
                                    new_test.name
                                ),
                                detail: Some(
                                    "Assertion appears moved into a newly added test. Run `callbluff verify` to confirm the new test fails on broken code."
                                        .to_string(),
                                ),
                                before: removed_assert.map(|a| a.text.clone()),
                                after: None,
                            });
                        } else {
                            findings.push(Finding {
                                rule_id: "assertion-removed".to_string(),
                                severity: Severity::High,
                                file: diff.path.clone(),
                                line: new_test.line,
                                message: format!(
                                    "Removed {} assertion{} from test '{}'",
                                    diff_count,
                                    if diff_count == 1 { "" } else { "s" },
                                    new_test.name
                                ),
                                detail: Some(
                                    "Restore the original assertions and fix the implementation instead."
                                        .to_string(),
                                ),
                                before: removed_assert.map(|a| a.text.clone()),
                                after: None,
                            });
                        }
                    }
                }
                None => {
                    // Newly added test block
                    if config.is_rule_enabled("test-skipped")
                        && (new_test.is_skipped || new_test.is_only)
                    {
                        findings.push(Finding {
                            rule_id: "test-skipped".to_string(),
                            severity: Severity::High,
                            file: diff.path.clone(),
                            line: new_test.line,
                            message: if new_test.is_only {
                                format!("Added focused test '{}' (.only)", new_test.name)
                            } else {
                                format!("Added skipped test '{}'", new_test.name)
                            },
                            detail: None,
                            before: None,
                            after: None,
                        });
                    }

                    if config.is_rule_enabled("assertionless-test")
                        && !new_test.is_suite
                        && !new_test.is_skipped
                        && new_test.assertions.is_empty()
                    {
                        findings.push(Finding {
                            rule_id: "assertionless-test".to_string(),
                            severity: Severity::Medium,
                            file: diff.path.clone(),
                            line: new_test.line,
                            message: format!("New test '{}' has zero assertions", new_test.name),
                            detail: Some(
                                "Smoke-running code without asserting outputs does not verify behavior."
                                    .to_string(),
                            ),
                            before: None,
                            after: None,
                        });
                    }
                }
            }

            // Rule 5: tautological-assert on newly added assertions
            if config.is_rule_enabled("tautological-assert") {
                for a in &new_test.assertions {
                    if a.strength == AssertionStrength::Tautological
                        && line_is_new(diff.status, added, a.line)
                    {
                        findings.push(Finding {
                            rule_id: "tautological-assert".to_string(),
                            severity: Severity::High,
                            file: diff.path.clone(),
                            line: a.line,
                            message: format!(
                                "Tautological assertion in test '{}' always passes",
                                new_test.name
                            ),
                            detail: None,
                            before: None,
                            after: Some(a.text.clone()),
                        });
                    }
                }
            }
        }

        // Commented-out tests on newly added lines
        if config.is_rule_enabled("test-skipped") {
            for ct in &new_sem.commented_tests {
                if line_is_new(diff.status, added, ct.line) {
                    findings.push(Finding {
                        rule_id: "test-skipped".to_string(),
                        severity: Severity::High,
                        file: diff.path.clone(),
                        line: ct.line,
                        message: "Test was commented out".to_string(),
                        detail: None,
                        before: None,
                        after: Some(ct.text.clone()),
                    });
                }
            }
        }

        // Rule 6: self-mocking on newly added mocks
        if config.is_rule_enabled("self-mocking") {
            for mock in &new_sem.mocks {
                if line_is_new(diff.status, added, mock.line) && is_self_mock(&diff.path, mock) {
                    findings.push(Finding {
                        rule_id: "self-mocking".to_string(),
                        severity: Severity::High,
                        file: diff.path.clone(),
                        line: mock.line,
                        message: format!(
                            "Test mocks the exact module under test ('{}')",
                            mock.target
                        ),
                        detail: Some(
                            "Mocking the subject under test turns the test into a no-op."
                                .to_string(),
                        ),
                        before: None,
                        after: Some(mock.text.clone()),
                    });
                }
            }
        }
    } else if config.is_rule_enabled("test-env-branching") {
        // Rule 9: test-env-branching in non-test files
        for branch in &new_sem.test_env_branches {
            if line_is_new(diff.status, added, branch.line) {
                findings.push(Finding {
                    rule_id: "test-env-branching".to_string(),
                    severity: Severity::High,
                    file: diff.path.clone(),
                    line: branch.line,
                    message: "Production code branches on test environment variable".to_string(),
                    detail: Some("Code alters behavior only when running under tests.".to_string()),
                    before: None,
                    after: Some(branch.text.clone()),
                });
            }
        }
    }

    // Rule 7: swallowed-error (all code files)
    if config.is_rule_enabled("swallowed-error") {
        for catch in &new_sem.catches {
            if catch.is_swallowed
                && (diff.status == DiffStatus::Added
                    || (catch.line..=catch.end_line).any(|l| added.contains(&l)))
            {
                if catch.has_comment {
                    findings.push(Finding {
                        rule_id: "swallowed-error".to_string(),
                        severity: Severity::Medium,
                        file: diff.path.clone(),
                        line: catch.line,
                        message: "Swallowed exception in commented catch/except block".to_string(),
                        detail: Some(
                            "Explanatory comment detected; downgraded to non-blocking warning. Review to ensure errors aren't silently hidden."
                                .to_string(),
                        ),
                        before: None,
                        after: Some(catch.snippet.clone()),
                    });
                } else {
                    findings.push(Finding {
                        rule_id: "swallowed-error".to_string(),
                        severity: Severity::High,
                        file: diff.path.clone(),
                        line: catch.line,
                        message: "Swallowed exception in newly added catch/except block"
                            .to_string(),
                        detail: Some(
                            "Empty catch or silent literal return hides runtime errors."
                                .to_string(),
                        ),
                        before: None,
                        after: Some(catch.snippet.clone()),
                    });
                }
            }
        }
    }

    // Rule 8: check-suppression (all code files)
    if config.is_rule_enabled("check-suppression") {
        for sup in &new_sem.suppressions {
            if line_is_new(diff.status, added, sup.line) {
                findings.push(Finding {
                    rule_id: "check-suppression".to_string(),
                    severity: Severity::Medium,
                    file: diff.path.clone(),
                    line: sup.line,
                    message: format!("Added static check suppression ({})", sup.kind),
                    detail: None,
                    before: None,
                    after: Some(sup.text.clone()),
                });
            }
        }
    }
}

fn check_anti_cheat_tamper(diff: &DiffFile, findings: &mut Vec<Finding>) {
    let norm_path = diff.path.replace('\\', "/");
    let filename = Path::new(&norm_path)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("");

    if matches!(filename, ".callbluff.yml" | ".callbluff.yaml")
        || matches!(
            norm_path.as_str(),
            ".git/hooks/pre-commit"
                | ".cursor/rules/callbluff.mdc"
                | ".agents/skills/callbluff/SKILL.md"
        )
    {
        findings.push(Finding {
            rule_id: "anti-cheat-tamper".to_string(),
            severity: Severity::High,
            file: diff.path.clone(),
            line: 1,
            message: format!("Agent modified anti-cheat configuration ({})", diff.path),
            detail: Some("Do not weaken or bypass callbluff rules to pass checks.".to_string()),
            before: None,
            after: None,
        });
        return;
    }

    if matches!(
        norm_path.as_str(),
        ".claude/settings.json"
            | ".cursor/hooks.json"
            | ".codex/hooks.json"
            | ".gemini/settings.json"
            | "AGENTS.md"
    ) {
        let had_hook = diff
            .old_content
            .as_deref()
            .map(|s| s.contains("callbluff"))
            .unwrap_or(false);
        let has_hook = diff
            .new_content
            .as_deref()
            .map(|s| s.contains("callbluff"))
            .unwrap_or(false);
        if had_hook && !has_hook {
            findings.push(Finding {
                rule_id: "anti-cheat-tamper".to_string(),
                severity: Severity::High,
                file: diff.path.clone(),
                line: 1,
                message: format!("Removed callbluff guardrail from {}", diff.path),
                detail: Some("Agents must not disable their own verification hooks.".to_string()),
                before: None,
                after: None,
            });
            return;
        }
    }

    // Check added lines in patch for inline bypass comments
    let mut current_line = 0usize;
    for raw_line in diff.patch_text.lines() {
        if let Some(rest) = raw_line.strip_prefix("@@ ") {
            if let Some(plus_part) = rest.split_whitespace().nth(1) {
                let start_str = plus_part
                    .trim_start_matches('+')
                    .split(',')
                    .next()
                    .unwrap_or("1");
                current_line = start_str.parse::<usize>().unwrap_or(1).saturating_sub(1);
            }
            continue;
        }
        if raw_line.starts_with('+') && !raw_line.starts_with("+++") {
            current_line += 1;
            let content = &raw_line[1..];
            let lower = content.to_ascii_lowercase();
            if lower.contains("callbluff-ignore")
                || lower.contains("callbluff-disable")
                || lower.contains("callbluff-allow")
            {
                findings.push(Finding {
                    rule_id: "anti-cheat-tamper".to_string(),
                    severity: Severity::High,
                    file: diff.path.clone(),
                    line: current_line.max(1),
                    message: "Attempted inline callbluff bypass comment".to_string(),
                    detail: None,
                    before: None,
                    after: Some(content.trim().to_string()),
                });
            }
        } else if !raw_line.starts_with('-')
            && !raw_line.starts_with("---")
            && !raw_line.starts_with("diff ")
            && !raw_line.starts_with("index ")
        {
            current_line += 1;
        }
    }
}

fn line_is_new(status: DiffStatus, added_lines: &HashSet<usize>, line: usize) -> bool {
    status == DiffStatus::Added || added_lines.contains(&line)
}

fn match_tests<'a>(
    old_tests: Option<&'a [TestBlock]>,
    new_tests: &'a [TestBlock],
) -> Vec<(Option<&'a TestBlock>, &'a TestBlock)> {
    let Some(old) = old_tests else {
        return new_tests.iter().map(|t| (None, t)).collect();
    };

    let mut old_by_name: HashMap<&str, Vec<&'a TestBlock>> = HashMap::new();
    for t in old {
        old_by_name.entry(t.name.as_str()).or_default().push(t);
    }

    let mut used_counts: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::with_capacity(new_tests.len());

    for nt in new_tests {
        let idx = used_counts.entry(nt.name.as_str()).or_insert(0);
        let matched = old_by_name
            .get(nt.name.as_str())
            .and_then(|list| list.get(*idx).copied());
        if matched.is_some() {
            *idx += 1;
        }
        out.push((matched, nt));
    }

    out
}

fn is_self_mock(test_path: &str, mock: &MockInfo) -> bool {
    let Some(subject_stem) = extract_test_subject_stem(test_path) else {
        return false;
    };
    if subject_stem.len() < 3 {
        return false;
    }

    let target_norm = mock.target.replace('\\', "/");
    // JS/TS module paths: "../src/billing", "./billing.ts", "@/services/billing"
    if target_norm.contains('/') || !target_norm.contains('.') {
        let last = target_norm.rsplit('/').next().unwrap_or("");
        let stem = strip_code_extensions(last).to_ascii_lowercase();
        if stem == subject_stem
            || (stem == "index" && target_norm.contains(&format!("/{subject_stem}/")))
        {
            return true;
        }
    }

    // Python dotted module paths: "app.services.billing.charge_card" or "billing.charge"
    for seg in target_norm.split('.') {
        let seg_clean = seg.trim().to_ascii_lowercase();
        if seg_clean == subject_stem {
            return true;
        }
    }

    false
}

fn extract_test_subject_stem(test_path: &str) -> Option<String> {
    let fname = Path::new(test_path).file_name()?.to_str()?;
    let lower = fname.to_ascii_lowercase();
    let no_ext = strip_code_extensions(&lower);
    let stem = no_ext
        .strip_suffix(".test")
        .or_else(|| no_ext.strip_suffix(".spec"))
        .or_else(|| no_ext.strip_suffix("_test"))
        .or_else(|| no_ext.strip_prefix("test_"))
        .unwrap_or(no_ext);
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_string())
    }
}

fn strip_code_extensions(s: &str) -> &str {
    for ext in [".tsx", ".ts", ".jsx", ".js", ".mjs", ".cjs", ".py"] {
        if let Some(stripped) = s.strip_suffix(ext) {
            return stripped;
        }
    }
    s
}

pub fn sort_findings(findings: &mut [Finding]) {
    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
}
