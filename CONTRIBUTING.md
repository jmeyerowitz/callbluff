# Contributing to callbluff

Thank you for helping keep AI coding agents honest!

## Ways to Contribute

- **Report a false positive or missed shortcut:** Open a bug report with a minimal before/after code snippet and the language (TypeScript, TSX, JavaScript, or Python).
- **Add or refine AST rules / language grammars:** See [CONTRIBUTING_RULES.md](CONTRIBUTING_RULES.md) for the rule architecture and false-positive bar (`<2%` across real repos).
- **Improve harness adapters or docs:** PRs for Antigravity, Claude Code, Cursor, OpenAI Codex, Gemini CLI, or CI integrations are very welcome.

## Local Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Pull Request Checklist

1. Include both a positive (cheating) and negative (legitimate refactor) test fixture for any rule change.
2. Keep core checks deterministic and local (zero LLM API calls).
3. Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` before opening a PR.
