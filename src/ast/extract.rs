use tree_sitter::Node;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssertionStrength {
    Strict,
    Loose,
    Tautological,
}

#[derive(Debug, Clone)]
pub struct AssertionInfo {
    pub line: usize,
    pub text: String,
    pub matcher: String,
    pub strength: AssertionStrength,
}

#[derive(Debug, Clone)]
pub struct TestBlock {
    pub name: String,
    pub line: usize,
    pub end_line: usize,
    pub is_skipped: bool,
    pub is_only: bool,
    pub is_suite: bool,
    pub assertions: Vec<AssertionInfo>,
}

#[derive(Debug, Clone)]
pub struct MockInfo {
    pub line: usize,
    pub target: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct CatchBlock {
    pub line: usize,
    pub end_line: usize,
    pub is_swallowed: bool,
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct Suppression {
    pub line: usize,
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct TestEnvBranch {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct CommentedTest {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Default, Clone)]
pub struct FileSemantics {
    pub tests: Vec<TestBlock>,
    pub mocks: Vec<MockInfo>,
    pub catches: Vec<CatchBlock>,
    pub suppressions: Vec<Suppression>,
    pub test_env_branches: Vec<TestEnvBranch>,
    pub commented_tests: Vec<CommentedTest>,
}

pub fn node_text<'a>(node: Node<'_>, src: &'a [u8]) -> &'a str {
    node.utf8_text(src).unwrap_or("")
}

pub fn one_line_snippet(text: &str, max_len: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_len {
        collapsed
    } else {
        let truncated: String = collapsed.chars().take(max_len.saturating_sub(3)).collect();
        format!("{truncated}...")
    }
}

pub fn strip_quotes(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"'))
            || (t.starts_with('\'') && t.ends_with('\''))
            || (t.starts_with('`') && t.ends_with('`')))
    {
        return t[1..t.len() - 1].to_string();
    }
    t.to_string()
}

pub fn normalize_expr(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
