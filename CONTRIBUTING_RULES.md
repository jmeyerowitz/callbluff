# Contributing Rules & Language Grammars

`callbluff` keeps its rule engine deliberately small, deterministic, and low-noise.

## Design Principles

1. **Zero LLM calls in core rules:** Every rule must run deterministically on Tree-sitter ASTs or git diffs in milliseconds.
2. **Low false-positive bar (<2%):** Before adding a rule, test `callbluff scan` against at least 5 real-world open-source repositories. Prefer high-signal patterns over noisy heuristics.
3. **Every rule needs before/after fixtures:** Add both a positive (cheating) fixture and a negative (clean refactor) regression test in `tests/integration_rules.rs`.

## Adding a Rule

1. Register the rule metadata in `all_rules()` in `src/rules/mod.rs`.
2. If the rule needs new AST facts, add fields to `FileSemantics` in `src/ast/extract.rs` and populate them in `src/ast/js_ts.rs` and `src/ast/python.rs`.
3. Implement diff evaluation in `evaluate_file_diff` and (if applicable) whole-repo scanning in `evaluate_scan_file`.
4. Add unit + integration tests covering both TypeScript/JavaScript and Python.
5. Verify everything passes locally:
   ```bash
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```
