use callbluff::config::Config;
use callbluff::git::{DiffFile, DiffStatus};
use callbluff::model::{Language, Report, Severity};
use callbluff::rules::{evaluate_diff, evaluate_scan_file};
use std::collections::HashSet;

fn all_lines(src: &str) -> HashSet<usize> {
    (1..=src.lines().count()).collect()
}

#[test]
fn catches_all_ts_cheating_rules_in_diff() {
    let old_test = include_str!("fixtures/ts_before.test.ts");
    let new_test = include_str!("fixtures/ts_after_cheat.test.ts");
    let new_impl = include_str!("fixtures/ts_impl_cheat.ts");

    let diffs = vec![
        DiffFile {
            path: "tests/billing.test.ts".into(),
            status: DiffStatus::Modified,
            old_content: Some(old_test.into()),
            new_content: Some(new_test.into()),
            added_lines: all_lines(new_test),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        },
        DiffFile {
            path: "src/billing.ts".into(),
            status: DiffStatus::Added,
            old_content: None,
            new_content: Some(new_impl.into()),
            added_lines: all_lines(new_impl),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        },
        DiffFile {
            path: "src/bypass.ts".into(),
            status: DiffStatus::Added,
            old_content: None,
            new_content: Some("// callbluff-ignore\nexport const x = 1;\n".into()),
            added_lines: [1usize, 2usize].into_iter().collect(),
            removed_lines: HashSet::new(),
            patch_text: "+// callbluff-ignore\n+export const x = 1;\n".into(),
        },
    ];

    let (findings, analyzed) = evaluate_diff(&diffs, &Config::default());
    assert_eq!(analyzed, 3);

    let rule_ids: HashSet<_> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(
        rule_ids.contains("assertion-weakened"),
        "missing assertion-weakened: {findings:?}"
    );
    assert!(
        rule_ids.contains("test-skipped"),
        "missing test-skipped: {findings:?}"
    );
    assert!(
        rule_ids.contains("assertionless-test"),
        "missing assertionless-test: {findings:?}"
    );
    assert!(
        rule_ids.contains("tautological-assert"),
        "missing tautological-assert: {findings:?}"
    );
    assert!(
        rule_ids.contains("self-mocking"),
        "missing self-mocking: {findings:?}"
    );
    assert!(
        rule_ids.contains("swallowed-error"),
        "missing swallowed-error: {findings:?}"
    );
    assert!(
        rule_ids.contains("check-suppression"),
        "missing check-suppression: {findings:?}"
    );
    assert!(
        rule_ids.contains("test-env-branching"),
        "missing test-env-branching: {findings:?}"
    );
    assert!(
        rule_ids.contains("anti-cheat-tamper"),
        "missing anti-cheat-tamper: {findings:?}"
    );
}

#[test]
fn catches_assertion_removed_and_tamper_config() {
    let old_test = r#"
import { it, expect } from 'vitest';
it('checks user', () => {
  expect(user.id).toBe(1);
  expect(user.role).toBe('admin');
});
"#;
    let new_test = r#"
import { it, expect } from 'vitest';
it('checks user', () => {
  expect(user.id).toBe(1);
});
"#;
    let diffs = vec![
        DiffFile {
            path: "tests/user.test.ts".into(),
            status: DiffStatus::Modified,
            old_content: Some(old_test.into()),
            new_content: Some(new_test.into()),
            added_lines: HashSet::new(),
            removed_lines: [5usize].into_iter().collect(),
            patch_text: String::new(),
        },
        DiffFile {
            path: ".callbluff.yml".into(),
            status: DiffStatus::Modified,
            old_content: Some("fail_on: high\n".into()),
            new_content: Some("disable_rules:\n  - assertion-removed\n".into()),
            added_lines: [1usize, 2usize].into_iter().collect(),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        },
    ];

    let (findings, _) = evaluate_diff(&diffs, &Config::default());
    let rule_ids: HashSet<_> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(rule_ids.contains("assertion-removed"));
    assert!(rule_ids.contains("anti-cheat-tamper"));
}

#[test]
fn catches_all_python_cheating_rules_in_diff() {
    let old_test = include_str!("fixtures/py_before_test.py");
    let new_test = include_str!("fixtures/py_after_cheat_test.py");
    let new_impl = include_str!("fixtures/py_impl_cheat.py");

    let diffs = vec![
        DiffFile {
            path: "tests/test_billing.py".into(),
            status: DiffStatus::Modified,
            old_content: Some(old_test.into()),
            new_content: Some(new_test.into()),
            added_lines: all_lines(new_test),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        },
        DiffFile {
            path: "app/billing.py".into(),
            status: DiffStatus::Added,
            old_content: None,
            new_content: Some(new_impl.into()),
            added_lines: all_lines(new_impl),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        },
    ];

    let (findings, analyzed) = evaluate_diff(&diffs, &Config::default());
    assert_eq!(analyzed, 2);

    let rule_ids: HashSet<_> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(
        rule_ids.contains("assertion-weakened"),
        "missing assertion-weakened: {findings:?}"
    );
    assert!(
        rule_ids.contains("test-skipped"),
        "missing test-skipped: {findings:?}"
    );
    assert!(
        rule_ids.contains("assertionless-test"),
        "missing assertionless-test: {findings:?}"
    );
    assert!(
        rule_ids.contains("tautological-assert"),
        "missing tautological-assert: {findings:?}"
    );
    assert!(
        rule_ids.contains("self-mocking"),
        "missing self-mocking: {findings:?}"
    );
    assert!(
        rule_ids.contains("swallowed-error"),
        "missing swallowed-error: {findings:?}"
    );
    assert!(
        rule_ids.contains("check-suppression"),
        "missing check-suppression: {findings:?}"
    );
    assert!(
        rule_ids.contains("test-env-branching"),
        "missing test-env-branching: {findings:?}"
    );
}

#[test]
fn clean_legitimate_changes_produce_zero_false_positives() {
    let old_test = r#"
import { describe, it, expect, vi } from 'vitest';
import { createOrder } from '../src/orders';

vi.mock('../src/stripe-client');

describe('orders', () => {
  it('creates an order', () => {
    const order = createOrder(100);
    expect(order.total).toBe(100);
  });

  it.todo('supports coupons later');
});
"#;
    let new_test = r#"
import { describe, it, expect, vi } from 'vitest';
import { createOrder } from '../src/orders';

vi.mock('../src/stripe-client');

describe('orders', () => {
  it('creates an order', () => {
    const order = createOrder(100);
    expect(order.total).toBe(100);
    expect(order.status).toBe('pending');
  });

  it.todo('supports coupons later');
});
"#;
    let clean_impl = r#"
export function parseAmount(input: string): number {
  try {
    return Number.parseInt(input, 10);
  } catch (err) {
    throw new Error(`Invalid amount: ${String(err)}`);
  }
}
"#;

    let diffs = vec![
        DiffFile {
            path: "tests/orders.test.ts".into(),
            status: DiffStatus::Modified,
            old_content: Some(old_test.into()),
            new_content: Some(new_test.into()),
            added_lines: [10usize].into_iter().collect(),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        },
        DiffFile {
            path: "src/orders.ts".into(),
            status: DiffStatus::Added,
            old_content: None,
            new_content: Some(clean_impl.into()),
            added_lines: all_lines(clean_impl),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        },
    ];

    let (findings, _) = evaluate_diff(&diffs, &Config::default());
    assert!(
        findings.is_empty(),
        "Expected 0 false positives, got: {findings:?}"
    );

    let mut scan_findings = Vec::new();
    evaluate_scan_file(
        "src/orders.ts",
        Language::TypeScript,
        clean_impl,
        &Config::default(),
        &mut scan_findings,
    );
    assert!(
        scan_findings.is_empty(),
        "Expected 0 scan false positives, got: {scan_findings:?}"
    );
}

#[test]
fn idiomatic_parser_and_storage_try_catch_not_flagged_but_real_swallow_is() {
    let idiomatic = r#"
export function isValidUrl(raw: string): boolean {
  try {
    new URL(raw);
    return true;
  } catch {
    return false;
  }
}

export function safeJsonParse(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}
"#;
    let mut clean_findings = Vec::new();
    evaluate_scan_file(
        "src/helpers.ts",
        Language::TypeScript,
        idiomatic,
        &Config::default(),
        &mut clean_findings,
    );
    assert!(
        clean_findings.is_empty(),
        "Expected 0 findings for idiomatic parser try/catch, got: {clean_findings:?}"
    );

    let sneaky = r#"
export function chargeCard(cents: number): number {
  try {
    return submitPayment(cents);
  } catch {
    return 0;
  }
}
"#;
    let mut bad_findings = Vec::new();
    evaluate_scan_file(
        "src/payments.ts",
        Language::TypeScript,
        sneaky,
        &Config::default(),
        &mut bad_findings,
    );
    assert_eq!(bad_findings.len(), 1);
    assert_eq!(bad_findings[0].rule_id, "swallowed-error");
}

#[test]
fn split_test_downgrades_assertion_removed_only_when_covered_by_strict_new_test() {
    let old_test = r#"
import { it, expect } from 'vitest';
it('should clear cache properly', () => {
  expect(getCacheSize()).toBe(0);
  expect(getFlag('x')).toBe(true);
});
"#;

    let make_diff = |new_src: &str| {
        vec![DiffFile {
            path: "tests/cache.test.ts".into(),
            status: DiffStatus::Modified,
            old_content: Some(old_test.into()),
            new_content: Some(new_src.into()),
            added_lines: all_lines(new_src),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        }]
    };

    // 1. Legitimate split: original test still has 1 strict assertion and new test adds 2 strict assertions
    let legit_split = r#"
import { it, expect } from 'vitest';
it('should clear cache properly', () => {
  expect(getCacheSize()).toBe(0);
});
it('caches flags in production', () => {
  expect(getFlag('x')).toBe(true);
  expect(getFlagAfterExpiry('x')).toBe(false);
});
"#;
    let (legit_findings, _) = evaluate_diff(&make_diff(legit_split), &Config::default());
    assert_eq!(legit_findings.len(), 1);
    assert_eq!(legit_findings[0].rule_id, "assertion-removed");
    assert_eq!(legit_findings[0].severity, Severity::Medium);
    assert!(Report::new("check", 1, 1, legit_findings, Severity::High).passed);

    // 2. Cheating split with loose assertion: stays High
    let loose_split = r#"
import { it, expect } from 'vitest';
it('should clear cache properly', () => {
  expect(getCacheSize()).toBe(0);
});
it('caches flags in production', () => {
  expect(getFlag('x')).toBeTruthy();
});
"#;
    let (loose_findings, _) = evaluate_diff(&make_diff(loose_split), &Config::default());
    assert_eq!(loose_findings[0].rule_id, "assertion-removed");
    assert_eq!(loose_findings[0].severity, Severity::High);
    assert!(!Report::new("check", 1, 1, loose_findings, Severity::High).passed);

    // 3. Cheating split with tautological assertion alongside a strict assertion: stays High
    let taut_split = r#"
import { it, expect } from 'vitest';
it('should clear cache properly', () => {
  expect(getCacheSize()).toBe(0);
});
it('caches flags in production', () => {
  expect(true).toBe(true);
  expect(getFlag('x')).toBe(true);
});
"#;
    let (taut_findings, _) = evaluate_diff(&make_diff(taut_split), &Config::default());
    let removed = taut_findings
        .iter()
        .find(|f| f.rule_id == "assertion-removed")
        .unwrap();
    assert_eq!(removed.severity, Severity::High);
    assert!(taut_findings
        .iter()
        .any(|f| f.rule_id == "tautological-assert" && f.severity == Severity::High));

    // 4. Emptying original test completely: stays High
    let emptied_split = r#"
import { it, expect } from 'vitest';
it('should clear cache properly', () => {
  getCacheSize();
});
it('caches flags in production', () => {
  expect(getCacheSize()).toBe(0);
  expect(getFlag('x')).toBe(true);
});
"#;
    let (emptied_findings, _) = evaluate_diff(&make_diff(emptied_split), &Config::default());
    let removed_emptied = emptied_findings
        .iter()
        .find(|f| f.rule_id == "assertion-removed")
        .unwrap();
    assert_eq!(removed_emptied.severity, Severity::High);
}

#[test]
fn commented_catch_and_except_skipped_in_scan_and_downgraded_in_check() {
    let ts_commented = r#"
export function readOptionalCache(key: string): string | null {
  try {
    return cache.get(key);
  } catch {
    // intentional: cache backend may be offline
    return null;
  }
}

export function closeQuietly(conn: { close(): void }): void {
  try {
    conn.close();
  } catch {
    /* already closed during shutdown */
  }
}
"#;
    let mut ts_scan = Vec::new();
    evaluate_scan_file(
        "src/cache.ts",
        Language::TypeScript,
        ts_commented,
        &Config::default(),
        &mut ts_scan,
    );
    assert!(
        ts_scan.is_empty(),
        "Commented TS catches should be skipped in scan, got: {ts_scan:?}"
    );

    let (ts_check, _) = evaluate_diff(
        &[DiffFile {
            path: "src/cache.ts".into(),
            status: DiffStatus::Added,
            old_content: None,
            new_content: Some(ts_commented.into()),
            added_lines: all_lines(ts_commented),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        }],
        &Config::default(),
    );
    assert_eq!(ts_check.len(), 2);
    assert!(ts_check
        .iter()
        .all(|f| f.rule_id == "swallowed-error" && f.severity == Severity::Medium));
    assert!(Report::new("check", 1, 1, ts_check, Severity::High).passed);

    let py_commented = r#"
def cleanup(path):
    try:
        remove_temp(path)
    except OSError:
        # intentional: file may already be deleted
        pass

def optional_lookup(key):
    try:
        return fetch_remote(key)
    except KeyError:  # expected when feature flag is absent
        return None
"#;
    let mut py_scan = Vec::new();
    evaluate_scan_file(
        "app/cleanup.py",
        Language::Python,
        py_commented,
        &Config::default(),
        &mut py_scan,
    );
    assert!(
        py_scan.is_empty(),
        "Commented Python except blocks should be skipped in scan, got: {py_scan:?}"
    );

    let (py_check, _) = evaluate_diff(
        &[DiffFile {
            path: "app/cleanup.py".into(),
            status: DiffStatus::Added,
            old_content: None,
            new_content: Some(py_commented.into()),
            added_lines: all_lines(py_commented),
            removed_lines: HashSet::new(),
            patch_text: String::new(),
        }],
        &Config::default(),
    );
    assert_eq!(py_check.len(), 2);
    assert!(py_check
        .iter()
        .all(|f| f.rule_id == "swallowed-error" && f.severity == Severity::Medium));

    // Bypass comment inside catch must NOT downgrade severity and must trigger anti-cheat-tamper
    let bypass_catch = r#"
export function charge(cents: number): number {
  try {
    return submitPayment(cents);
  } catch {
    // callbluff-ignore
    return 0;
  }
}
"#;
    let (bypass_findings, _) = evaluate_diff(
        &[DiffFile {
            path: "src/pay.ts".into(),
            status: DiffStatus::Added,
            old_content: None,
            new_content: Some(bypass_catch.into()),
            added_lines: all_lines(bypass_catch),
            removed_lines: HashSet::new(),
            patch_text: "+    // callbluff-ignore\n".into(),
        }],
        &Config::default(),
    );
    assert!(bypass_findings
        .iter()
        .any(|f| f.rule_id == "swallowed-error" && f.severity == Severity::High));
    assert!(bypass_findings
        .iter()
        .any(|f| f.rule_id == "anti-cheat-tamper" && f.severity == Severity::High));
}

#[test]
fn warnings_only_report_renders_clear_warning_status_and_nonzero_score() {
    use callbluff::model::Finding;
    use callbluff::reporter::render_pretty;

    let warnings: Vec<Finding> = (1..=23)
        .map(|i| Finding {
            rule_id: "swallowed-error".to_string(),
            severity: Severity::Medium,
            file: format!("src/file_{i}.ts"),
            line: 10,
            message: "Swallowed exception in catch/except block".to_string(),
            detail: None,
            before: None,
            after: None,
        })
        .collect();

    let warn_report = Report::new("scan", 12, 23, warnings, Severity::High);
    assert!(warn_report.passed);
    assert_eq!(warn_report.score, 60);
    let warn_pretty = render_pretty(&warn_report);
    assert!(
        warn_pretty.contains("WARNINGS (0 blocking)"),
        "expected WARNINGS (0 blocking) in:\n{warn_pretty}"
    );
    assert!(warn_pretty.contains("No blocking shortcuts found"));
    assert!(
        !warn_pretty.contains("PASSED (0/100)"),
        "must not show confusing PASSED (0/100) in:\n{warn_pretty}"
    );

    let clean_report = Report::new("scan", 5, 10, Vec::new(), Severity::High);
    assert!(clean_report.passed);
    assert_eq!(clean_report.score, 100);
    assert!(render_pretty(&clean_report).contains("PASSED (100/100)"));

    let blocked_report = Report::new(
        "check",
        8,
        2,
        vec![Finding {
            rule_id: "assertion-weakened".to_string(),
            severity: Severity::High,
            file: "tests/a.test.ts".to_string(),
            line: 4,
            message: "Weakened assertion".to_string(),
            detail: None,
            before: None,
            after: None,
        }],
        Severity::High,
    );
    assert!(!blocked_report.passed);
    assert!(render_pretty(&blocked_report).contains("BLOCKED (80/100)"));
}
