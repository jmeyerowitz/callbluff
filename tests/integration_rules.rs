use callbluff::config::Config;
use callbluff::git::{DiffFile, DiffStatus};
use callbluff::model::Language;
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
