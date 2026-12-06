use crate::ast::extract::{
    node_text, normalize_expr, one_line_snippet, strip_quotes, AssertionInfo, AssertionStrength,
    CatchBlock, CommentedTest, FileSemantics, MockInfo, Suppression, TestBlock, TestEnvBranch,
};
use regex::Regex;
use std::sync::OnceLock;
use tree_sitter::{Node, Tree};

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
        "except_clause" => {
            inspect_except(node, src, sem);
        }
        "decorated_definition" => {
            inspect_decorated(node, src, is_test_file, sem);
            return;
        }
        "function_definition" => {
            if is_test_file {
                if let Some(tb) = extract_test_function(node, src, false, false) {
                    sem.tests.push(tb);
                    walk_non_test_details(node, src, is_test_file, sem);
                    return;
                }
            }
        }
        "call" => {
            if let Some(mock) = try_extract_mock_call(node, src) {
                sem.mocks.push(mock);
            }
        }
        "if_statement" | "conditional_expression" if !is_test_file => {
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
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "comment" => inspect_comment(child, src, is_test_file, sem),
            "except_clause" => {
                inspect_except(child, src, sem);
                walk_non_test_details(child, src, is_test_file, sem);
            }
            "call" => {
                if let Some(mock) = try_extract_mock_call(child, src) {
                    sem.mocks.push(mock);
                }
                walk_non_test_details(child, src, is_test_file, sem);
            }
            _ => walk_non_test_details(child, src, is_test_file, sem),
        }
    }
}

fn inspect_decorated(node: Node<'_>, src: &[u8], is_test_file: bool, sem: &mut FileSemantics) {
    let mut is_skipped = false;
    let mut decorators = Vec::new();
    let mut def_node = None;

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "decorator" {
            let dec_text = node_text(child, src);
            decorators.push(dec_text);
            if dec_text.contains("pytest.mark.skip")
                || dec_text.contains("pytest.mark.xfail")
                || dec_text.contains("unittest.skip")
            {
                is_skipped = true;
            }
            if let Some(mock) = try_extract_patch_decorator(child, src) {
                sem.mocks.push(mock);
            }
        } else if child.kind() == "function_definition" {
            def_node = Some(child);
        }
    }

    if is_test_file {
        if let Some(fn_node) = def_node {
            if let Some(tb) = extract_test_function(fn_node, src, is_skipped, false) {
                sem.tests.push(tb);
                walk_non_test_details(fn_node, src, is_test_file, sem);
                return;
            }
        }
    }

    let mut c2 = node.walk();
    for child in node.children(&mut c2) {
        if child.kind() != "decorator" {
            walk_file(child, src, is_test_file, sem);
        }
    }
}

fn extract_test_function(
    node: Node<'_>,
    src: &[u8],
    decorator_skipped: bool,
    is_only: bool,
) -> Option<TestBlock> {
    let name_node = node.child_by_field_name("name")?;
    let name = node_text(name_node, src).to_string();
    if !name.starts_with("test_") {
        return None;
    }

    let line = node.start_position().row + 1;
    let end_line = node.end_position().row + 1;
    let body = node.child_by_field_name("body")?;

    let body_text = node_text(body, src);
    let call_skipped = body_text.contains("pytest.skip(") || body_text.contains("self.skipTest(");

    let mut assertions = Vec::new();
    collect_assertions(body, src, &mut assertions);

    Some(TestBlock {
        name,
        line,
        end_line,
        is_skipped: decorator_skipped || call_skipped,
        is_only,
        is_suite: false,
        assertions,
    })
}

fn collect_assertions(node: Node<'_>, src: &[u8], out: &mut Vec<AssertionInfo>) {
    match node.kind() {
        "assert_statement" => {
            out.push(classify_assert_stmt(node, src));
            return;
        }
        "call" => {
            if let Some(info) = try_extract_unittest_or_pytest_assert(node, src) {
                out.push(info);
                return;
            }
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_assertions(child, src, out);
    }
}

fn classify_assert_stmt(node: Node<'_>, src: &[u8]) -> AssertionInfo {
    let line = node.start_position().row + 1;
    let text = one_line_snippet(node_text(node, src), 120);

    let mut cursor = node.walk();
    let Some(expr) = node.named_children(&mut cursor).next() else {
        return AssertionInfo {
            line,
            text,
            matcher: "assert".to_string(),
            strength: AssertionStrength::Loose,
        };
    };

    let expr_text = node_text(expr, src).trim();
    if expr_text == "True" || expr_text == "1" {
        return AssertionInfo {
            line,
            text,
            matcher: "assert".to_string(),
            strength: AssertionStrength::Tautological,
        };
    }

    if expr.kind() == "comparison_operator" {
        let comp_norm = normalize_expr(expr_text);
        if comp_norm.ends_with("isnotNone") || comp_norm.ends_with("isNone") {
            return AssertionInfo {
                line,
                text,
                matcher: "assert_is_not_none".to_string(),
                strength: AssertionStrength::Loose,
            };
        }

        // Check self-comparison `x == x`
        let mut cc = expr.walk();
        let children: Vec<_> = expr.named_children(&mut cc).collect();
        if children.len() == 2 {
            let lhs = normalize_expr(node_text(children[0], src));
            let rhs = normalize_expr(node_text(children[1], src));
            if !lhs.is_empty() && lhs == rhs && expr_text.contains("==") {
                return AssertionInfo {
                    line,
                    text,
                    matcher: "assert_eq".to_string(),
                    strength: AssertionStrength::Tautological,
                };
            }
        }

        return AssertionInfo {
            line,
            text,
            matcher: "assert_cmp".to_string(),
            strength: AssertionStrength::Strict,
        };
    }

    AssertionInfo {
        line,
        text,
        matcher: "assert".to_string(),
        strength: AssertionStrength::Loose,
    }
}

fn try_extract_unittest_or_pytest_assert(node: Node<'_>, src: &[u8]) -> Option<AssertionInfo> {
    let func = node.child_by_field_name("function")?;
    let func_text = normalize_expr(node_text(func, src));
    let line = node.start_position().row + 1;
    let text = one_line_snippet(node_text(node, src), 120);

    if func_text == "pytest.raises" || func_text == "pytest.warns" {
        return Some(AssertionInfo {
            line,
            text,
            matcher: func_text,
            strength: AssertionStrength::Strict,
        });
    }

    if let Some(method) = func_text.strip_prefix("self.assert") {
        let full_method = format!("assert{method}");
        let strength = match full_method.as_str() {
            "assertTrue" | "assertFalse" | "assertIsNotNone" | "assertIsNone" => {
                if text.contains("(True)") {
                    AssertionStrength::Tautological
                } else {
                    AssertionStrength::Loose
                }
            }
            _ => AssertionStrength::Strict,
        };
        return Some(AssertionInfo {
            line,
            text,
            matcher: full_method,
            strength,
        });
    }

    None
}

fn try_extract_patch_decorator(node: Node<'_>, src: &[u8]) -> Option<MockInfo> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "call" {
            return try_extract_mock_call(child, src);
        }
    }
    None
}

fn try_extract_mock_call(node: Node<'_>, src: &[u8]) -> Option<MockInfo> {
    let func = node.child_by_field_name("function")?;
    let func_text = normalize_expr(node_text(func, src));

    if matches!(
        func_text.as_str(),
        "patch" | "mock.patch" | "unittest.mock.patch" | "patch.object" | "mock.patch.object"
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

fn inspect_except(node: Node<'_>, src: &[u8], sem: &mut FileSemantics) {
    let line = node.start_position().row + 1;
    let end_line = node.end_position().row + 1;

    // In tree-sitter-python, the suite/block is the last named child of except_clause
    let mut cursor = node.walk();
    let Some(block) = node
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "block")
        .last()
    else {
        return;
    };

    let mut stmts = Vec::new();
    let mut bc = block.walk();
    for child in block.named_children(&mut bc) {
        if child.kind() != "comment" {
            stmts.push(child);
        }
    }

    let is_swallowed = if stmts.is_empty() {
        true
    } else if stmts.len() == 1 {
        let stmt = stmts[0];
        match stmt.kind() {
            "pass_statement" | "continue_statement" => true,
            "expression_statement" => normalize_expr(node_text(stmt, src)) == "...",
            "return_statement" => {
                let mut rc = stmt.walk();
                let exprs: Vec<_> = stmt.named_children(&mut rc).collect();
                if exprs.is_empty() {
                    true
                } else {
                    matches!(
                        normalize_expr(node_text(exprs[0], src)).as_str(),
                        "None" | "True" | "False" | "0" | "\"\"" | "''" | "[]" | "{}"
                    )
                }
            }
            _ => false,
        }
    } else {
        false
    };

    let has_comment = crate::ast::extract::node_has_explanatory_comment(node, src);

    sem.catches.push(CatchBlock {
        line,
        end_line,
        is_swallowed,
        has_comment,
        snippet: one_line_snippet(node_text(node, src), 120),
    });
}

fn inspect_comment(node: Node<'_>, src: &[u8], is_test_file: bool, sem: &mut FileSemantics) {
    let text = node_text(node, src);
    let line = node.start_position().row + 1;

    for token in [
        "type: ignore",
        "type:ignore",
        "noqa",
        "pylint: disable",
        "pyright: ignore",
    ] {
        if text.contains(token) {
            sem.suppressions.push(Suppression {
                line,
                kind: format!("# {token}"),
                text: one_line_snippet(text, 120),
            });
            break;
        }
    }

    if is_test_file {
        static PY_COMMENTED_TEST_RE: OnceLock<Regex> = OnceLock::new();
        let re = PY_COMMENTED_TEST_RE
            .get_or_init(|| Regex::new(r"^\s*#\s*(?:async\s+)?def\s+test_").unwrap());
        if re.is_match(text) {
            sem.commented_tests.push(CommentedTest {
                line,
                text: one_line_snippet(text, 120),
            });
        }
    }
}

fn check_test_env_branch(node: Node<'_>, src: &[u8], sem: &mut FileSemantics) {
    let text = node_text(node, src);
    if text.contains("PYTEST_CURRENT_TEST") || text.contains("UNITTEST_RUNNING") {
        sem.test_env_branches.push(TestEnvBranch {
            line: node.start_position().row + 1,
            text: one_line_snippet(text, 120),
        });
    }
}
