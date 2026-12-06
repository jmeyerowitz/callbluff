use crate::ast::extract::{
    node_text, normalize_expr, one_line_snippet, strip_quotes, AssertionInfo, AssertionStrength,
    CatchBlock, CommentedTest, FileSemantics, MockInfo, Suppression, TestBlock, TestEnvBranch,
};
use regex::Regex;
use std::sync::OnceLock;
use tree_sitter::{Node, Tree};

const STRICT_MATCHERS: &[&str] = &[
    "toBe",
    "toEqual",
    "toStrictEqual",
    "toMatch",
    "toMatchInlineSnapshot",
    "toMatchSnapshot",
    "toContain",
    "toContainEqual",
    "toHaveLength",
    "toThrow",
    "toThrowError",
    "toHaveBeenCalledWith",
    "toHaveBeenCalledTimes",
    "toHaveBeenLastCalledWith",
    "toHaveBeenNthCalledWith",
    "toHaveReturnedWith",
    "toHaveProperty",
    "toHaveTextContent",
    "toHaveAttribute",
    "toHaveValue",
    "toHaveURL",
    "toHaveTitle",
    "toBeVisible",
    "toBeDisabled",
    "toBeChecked",
    "toHaveStatus",
];

const LOOSE_MATCHERS: &[&str] = &[
    "toBeTruthy",
    "toBeDefined",
    "toBeFalsy",
    "toBeNull",
    "toBeUndefined",
    "toBeGreaterThan",
    "toBeGreaterThanOrEqual",
    "toBeLessThan",
    "toBeLessThanOrEqual",
    "toBeNaN",
    "toMatchObject",
    "toHaveBeenCalled",
];

pub fn extract(tree: &Tree, source: &str, is_test_file: bool) -> FileSemantics {
    let mut sem = FileSemantics::default();
    let src = source.as_bytes();
    walk_file(tree.root_node(), src, is_test_file, &mut sem);
    sem
}

fn walk_file(node: Node<'_>, src: &[u8], is_test_file: bool, sem: &mut FileSemantics) {
    match node.kind() {
        "comment" => {
            inspect_comment(node, src, is_test_file, sem);
            return;
        }
        "catch_clause" => {
            inspect_catch(node, src, sem);
        }
        "call_expression" => {
            if let Some(mock) = try_extract_mock(node, src) {
                sem.mocks.push(mock);
            }
            if is_test_file {
                if let Some(test_block) = try_extract_test_block(node, src) {
                    sem.tests.push(test_block);
                    // Also recurse for catches/comments/nested tests inside suites,
                    // but if it's a leaf test we already collected its assertions.
                    if !sem.tests.last().map(|t| t.is_suite).unwrap_or(false) {
                        // Still inspect comments/catches inside the test body without re-adding the test itself.
                        let mut cursor = node.walk();
                        for child in node.children(&mut cursor) {
                            walk_non_test_details(child, src, is_test_file, sem);
                        }
                        return;
                    }
                }
            }
        }
        "if_statement" | "ternary_expression" if !is_test_file => {
            check_test_env_branch(node, src, sem);
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_file(child, src, is_test_file, sem);
    }
}

fn walk_non_test_details(node: Node<'_>, src: &[u8], is_test_file: bool, sem: &mut FileSemantics) {
    match node.kind() {
        "comment" => {
            inspect_comment(node, src, is_test_file, sem);
            return;
        }
        "catch_clause" => {
            inspect_catch(node, src, sem);
        }
        "call_expression" => {
            if let Some(mock) = try_extract_mock(node, src) {
                sem.mocks.push(mock);
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_non_test_details(child, src, is_test_file, sem);
    }
}

fn try_extract_test_block(node: Node<'_>, src: &[u8]) -> Option<TestBlock> {
    let func = node.child_by_field_name("function")?;
    let func_text = normalize_expr(node_text(func, src));

    // Identify base test call or .each(...) call
    let base_name = if let Some(idx) = func_text.find(".each(") {
        &func_text[..idx]
    } else {
        func_text.as_str()
    };

    let (is_test, is_suite, is_skipped, is_only) = match base_name {
        "it" | "test" | "it.concurrent" | "test.concurrent" => (true, false, false, false),
        "it.skip" | "test.skip" | "xit" | "xtest" | "test.fixme" | "it.fixme" | "it.todo"
        | "test.todo" => (true, false, true, false),
        "it.only" | "test.only" | "fit" | "ftest" => (true, false, false, true),
        "describe.skip" | "xdescribe" | "suite.skip" | "xsuite" => (true, true, true, false),
        "describe.only" | "fdescribe" | "suite.only" => (true, true, false, true),
        _ => return None,
    };

    if !is_test {
        return None;
    }

    let args = node.child_by_field_name("arguments")?;
    let mut named_args = Vec::new();
    let mut cursor = args.walk();
    for child in args.named_children(&mut cursor) {
        named_args.push(child);
    }
    if named_args.is_empty() {
        return None;
    }

    let name = strip_quotes(node_text(named_args[0], src));
    let line = node.start_position().row + 1;
    let end_line = node.end_position().row + 1;

    let mut assertions = Vec::new();
    if !is_suite {
        if let Some(last_arg) = named_args.last() {
            collect_assertions(*last_arg, src, &mut assertions);
        }
    }

    Some(TestBlock {
        name,
        line,
        end_line,
        is_skipped,
        is_only,
        is_suite,
        assertions,
    })
}

fn collect_assertions(node: Node<'_>, src: &[u8], out: &mut Vec<AssertionInfo>) {
    if node.kind() == "call_expression" {
        if let Some(info) = try_extract_assertion(node, src) {
            out.push(info);
            // Do not descend into the same expect(...).matcher(...) call so we don't double count.
            return;
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_assertions(child, src, out);
    }
}

fn try_extract_assertion(node: Node<'_>, src: &[u8]) -> Option<AssertionInfo> {
    let func = node.child_by_field_name("function")?;
    let line = node.start_position().row + 1;
    let full_text = one_line_snippet(node_text(node, src), 120);

    // Pattern 1: expect(subject)...matcher(arg)
    if func.kind() == "member_expression" {
        let prop = func.child_by_field_name("property")?;
        let matcher = node_text(prop, src).to_string();

        if let Some(subject_node) = find_expect_subject(func, src) {
            let subject_text = node_text(subject_node, src);
            let args_node = node.child_by_field_name("arguments");
            let first_arg = args_node.and_then(|a| a.named_child(0));
            let arg_text = first_arg.map(|n| node_text(n, src)).unwrap_or("");

            let strength = classify_expect_assertion(&matcher, subject_text, arg_text);
            return Some(AssertionInfo {
                line,
                text: full_text,
                matcher,
                strength,
            });
        }

        // Pattern 2: assert.<method>(...)
        if let Some(obj) = func.child_by_field_name("object") {
            let obj_name = node_text(obj, src);
            if obj_name == "assert" {
                let strength = match matcher.as_str() {
                    "ok" => {
                        let first_arg = node
                            .child_by_field_name("arguments")
                            .and_then(|a| a.named_child(0))
                            .map(|n| node_text(n, src))
                            .unwrap_or("");
                        if is_trivial_truthy_literal(first_arg) {
                            AssertionStrength::Tautological
                        } else {
                            AssertionStrength::Loose
                        }
                    }
                    "strictEqual" | "deepStrictEqual" | "deepEqual" | "equal" | "throws"
                    | "rejects" | "match" | "notStrictEqual" | "notEqual" => {
                        AssertionStrength::Strict
                    }
                    _ => AssertionStrength::Strict,
                };
                return Some(AssertionInfo {
                    line,
                    text: full_text,
                    matcher: format!("assert.{matcher}"),
                    strength,
                });
            }
        }
    }

    // Pattern 3: bare assert(cond)
    if func.kind() == "identifier" && node_text(func, src) == "assert" {
        let first_arg = node
            .child_by_field_name("arguments")
            .and_then(|a| a.named_child(0))
            .map(|n| node_text(n, src))
            .unwrap_or("");
        let strength = if is_trivial_truthy_literal(first_arg) {
            AssertionStrength::Tautological
        } else {
            AssertionStrength::Loose
        };
        return Some(AssertionInfo {
            line,
            text: full_text,
            matcher: "assert".to_string(),
            strength,
        });
    }

    None
}

fn find_expect_subject<'a>(member: Node<'a>, src: &[u8]) -> Option<Node<'a>> {
    let mut cur = member.child_by_field_name("object")?;
    loop {
        match cur.kind() {
            "call_expression" => {
                let callee = cur.child_by_field_name("function")?;
                let callee_name = node_text(callee, src);
                if callee_name == "expect" {
                    let args = cur.child_by_field_name("arguments")?;
                    let mut c = args.walk();
                    return args.named_children(&mut c).next();
                }
                return None;
            }
            "member_expression" => {
                let prop = cur.child_by_field_name("property")?;
                let prop_name = node_text(prop, src);
                if matches!(prop_name, "not" | "resolves" | "rejects") {
                    cur = cur.child_by_field_name("object")?;
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
}

fn classify_expect_assertion(matcher: &str, subject: &str, arg: &str) -> AssertionStrength {
    let subj_norm = normalize_expr(subject);
    let arg_norm = normalize_expr(arg);

    // Direct self-comparison: expect(x).toBe(x), expect(true).toBe(true), expect(1).toEqual(1)
    if matches!(matcher, "toBe" | "toEqual" | "toStrictEqual")
        && !subj_norm.is_empty()
        && subj_norm == arg_norm
    {
        return AssertionStrength::Tautological;
    }

    if (matcher == "toBeTruthy" && is_trivial_truthy_literal(subject))
        || (matcher == "toBeDefined" && is_literal_expr(subject))
        || (matcher == "toBeNull" && subj_norm == "null")
        || (matcher == "toBeUndefined" && subj_norm == "undefined")
        || (matcher == "toBeFalsy"
            && matches!(
                subj_norm.as_str(),
                "false" | "null" | "undefined" | "0" | "\"\"" | "''"
            ))
    {
        return AssertionStrength::Tautological;
    }

    if STRICT_MATCHERS.contains(&matcher) {
        return AssertionStrength::Strict;
    }
    if LOOSE_MATCHERS.contains(&matcher) {
        return AssertionStrength::Loose;
    }

    // Playwright / custom `expect(locator).toHave...` are generally strict
    if matcher.starts_with("toHave") || matcher.starts_with("toBe") && matcher != "toBeTruthy" {
        AssertionStrength::Strict
    } else {
        AssertionStrength::Loose
    }
}

fn is_trivial_truthy_literal(expr: &str) -> bool {
    let t = expr.trim();
    t == "true"
        || t == "1"
        || t.starts_with('{')
        || t.starts_with('[')
        || (t.len() >= 3
            && ((t.starts_with('"') && t.ends_with('"'))
                || (t.starts_with('\'') && t.ends_with('\''))))
}

fn is_literal_expr(expr: &str) -> bool {
    let t = expr.trim();
    matches!(t, "true" | "false" | "null")
        || t.parse::<f64>().is_ok()
        || t.starts_with('"')
        || t.starts_with('\'')
        || t.starts_with('`')
        || t.starts_with('{')
        || t.starts_with('[')
}

fn try_extract_mock(node: Node<'_>, src: &[u8]) -> Option<MockInfo> {
    let func = node.child_by_field_name("function")?;
    let func_text = normalize_expr(node_text(func, src));

    if matches!(
        func_text.as_str(),
        "vi.mock" | "jest.mock" | "vi.doMock" | "jest.doMock"
    ) {
        let args = node.child_by_field_name("arguments")?;
        let mut c = args.walk();
        let first = args.named_children(&mut c).next()?;
        let target = strip_quotes(node_text(first, src));
        return Some(MockInfo {
            line: node.start_position().row + 1,
            target,
            text: one_line_snippet(node_text(node, src), 120),
        });
    }
    None
}

fn inspect_catch(node: Node<'_>, src: &[u8], sem: &mut FileSemantics) {
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let line = node.start_position().row + 1;
    let end_line = node.end_position().row + 1;

    let mut stmts = Vec::new();
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        if child.kind() != "comment" && child.kind() != "empty_statement" {
            stmts.push(child);
        }
    }

    let is_swallowed = if stmts.is_empty() {
        true
    } else if stmts.len() == 1 && stmts[0].kind() == "return_statement" {
        let ret = stmts[0];
        let mut rc = ret.walk();
        let exprs: Vec<_> = ret
            .named_children(&mut rc)
            .filter(|n| n.kind() != "comment")
            .collect();
        if exprs.is_empty() {
            true
        } else {
            is_trivial_fallback_literal(node_text(exprs[0], src))
        }
    } else {
        false
    };

    if is_swallowed && is_idiomatic_try_catch(node, src) {
        return;
    }

    let has_comment = crate::ast::extract::node_has_explanatory_comment(node, src);

    sem.catches.push(CatchBlock {
        line,
        end_line,
        is_swallowed,
        has_comment,
        snippet: one_line_snippet(node_text(node, src), 120),
    });
}

fn is_idiomatic_try_catch(catch_node: Node<'_>, src: &[u8]) -> bool {
    let Some(try_stmt) = catch_node.parent() else {
        return false;
    };
    let Some(try_body) = try_stmt.child_by_field_name("body") else {
        return false;
    };
    let try_lines = try_body
        .end_position()
        .row
        .saturating_sub(try_body.start_position().row)
        + 1;
    if try_lines > 6 {
        return false;
    }
    let body_text = node_text(try_body, src);
    const IDIOMATIC_PATTERNS: &[&str] = &[
        "new URL(",
        "JSON.parse(",
        "sessionStorage",
        "localStorage",
        "decodeURIComponent(",
        "decodeURI(",
        "atob(",
        "btoa(",
        "new RegExp(",
        "Date.parse(",
        "new Date(",
    ];
    IDIOMATIC_PATTERNS.iter().any(|p| body_text.contains(p))
}

fn is_trivial_fallback_literal(expr: &str) -> bool {
    let norm = normalize_expr(expr);
    matches!(
        norm.as_str(),
        "null" | "undefined" | "true" | "false" | "0" | "\"\"" | "''" | "[]" | "{}"
    )
}

fn inspect_comment(node: Node<'_>, src: &[u8], is_test_file: bool, sem: &mut FileSemantics) {
    let text = node_text(node, src);
    let line = node.start_position().row + 1;

    for token in [
        "@ts-ignore",
        "@ts-expect-error",
        "@ts-nocheck",
        "eslint-disable",
        "biome-ignore",
    ] {
        if text.contains(token) {
            sem.suppressions.push(Suppression {
                line,
                kind: token.to_string(),
                text: one_line_snippet(text, 120),
            });
            break;
        }
    }

    if is_test_file {
        static COMMENTED_TEST_RE: OnceLock<Regex> = OnceLock::new();
        let re = COMMENTED_TEST_RE.get_or_init(|| {
            Regex::new(r"(?m)^\s*(?://|/\*|\*)\s*(?:it|test|describe)\s*(?:\.\s*(?:skip|only|concurrent))?\s*\(")
                .unwrap()
        });
        if re.is_match(text) {
            sem.commented_tests.push(CommentedTest {
                line,
                text: one_line_snippet(text, 120),
            });
        }
    }
}

fn check_test_env_branch(node: Node<'_>, src: &[u8], sem: &mut FileSemantics) {
    let cond = match node.child_by_field_name("condition") {
        Some(c) => c,
        None => return,
    };
    let cond_text = node_text(cond, src);
    let norm = normalize_expr(cond_text);

    let is_test_env = (norm.contains("NODE_ENV")
        && (norm.contains("'test'") || norm.contains("\"test\"")))
        || norm.contains("VITEST")
        || norm.contains("JEST_WORKER_ID");

    if is_test_env {
        sem.test_env_branches.push(TestEnvBranch {
            line: node.start_position().row + 1,
            text: one_line_snippet(cond_text, 120),
        });
    }
}
