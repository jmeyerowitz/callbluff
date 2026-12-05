# callbluff

**Call your AI agent's bluff.** Deterministic, zero-LLM-cost anti-cheat in Rust for AI coding agents.

When coding agents get stuck on a failing test, they often earn a green build the easy way: weakening `toBe(...)` into `toBeTruthy()`, mocking the module under test, adding `.skip`, swallowing exceptions in `catch {}`, or slipping in `@ts-ignore`.

`callbluff` catches those shortcuts in milliseconds using native **Tree-sitter AST diffing** and **ephemeral git worktree verification**—before the agent tells you *"All tests pass!"* or opens a PR.

![callbluff catching AI test shortcuts](https://github.com/jmeyerowitz/callbluff/releases/download/v0.1.2/callbluff-demo.gif)

> [Watch the 1080p demo with voiceover (MP4)](https://github.com/jmeyerowitz/callbluff/releases/download/v0.1.2/callbluff-demo.mp4)

---

## Quickstart

### Install

**Homebrew (macOS & Linux):**
```bash
brew install jmeyerowitz/tap/callbluff
```

**Shell installer (macOS & Linux):**
```bash
curl -fsSL https://raw.githubusercontent.com/jmeyerowitz/callbluff/main/install.sh | sh
```

**From source (Cargo):**
```bash
cargo install --git https://github.com/jmeyerowitz/callbluff
```

### Run it right now on any repo

```bash
# Scan an existing repo for AI testing shortcuts
callbluff scan

# Check your current git diff (staged, unstaged, and untracked files)
callbluff check

# Check a branch against main in CI
callbluff check origin/main --format sarif
```

Example output when an agent tries to fake green:

```text
✗ BLUFF CALLED — 2 shortcuts blocked (12ms)

1. [assertion-weakened] tests/billing.test.ts:9 [high]
   Strict assertion weakened in test 'calculates total with tax and discount'
   - expect(invoice.total).toBe(104.25)
   + expect(invoice.total).toBeGreaterThan(0)
   Strict equality/value check was downgraded to a loose truthiness/existence check.

2. [swallowed-error] src/billing.ts:8 [high]
   Swallowed exception in newly added catch/except block
   + catch { return 0; }
   Empty catch or silent literal return hides runtime errors.
```

---

## Works With Every AI Harness

One Rust binary supports **Claude Code, Cursor, OpenAI Codex, Gemini CLI, Antigravity**, and standard Git hooks—via native blocking Stop/AfterAgent hooks, workspace rules, and a built-in stdio MCP server (`callbluff mcp`).

```bash
# Configure all supported harnesses + git pre-commit in one command
callbluff hook init --all

# Or target a specific harness:
callbluff hook init --claude --pre-commit
callbluff hook init --cursor
callbluff hook init --codex
callbluff hook init --gemini
callbluff hook init --antigravity
```

| Harness | What `callbluff hook init` configures |
| :--- | :--- |
| **Claude Code** | `Stop` hook in `.claude/settings.json` (exits `2` on shortcuts so Claude fixes them before stopping) + `.mcp.json` |
| **Cursor** | `stop` hook in `.cursor/hooks.json` + `.cursor/mcp.json` + always-apply rule in `.cursor/rules/callbluff.mdc` |
| **OpenAI Codex** | `Stop` hook in `.codex/hooks.json` + `[mcp_servers.callbluff]` in `.codex/config.toml` + `AGENTS.md` rule |
| **Gemini CLI** | `AfterAgent` blocking hook (`callbluff hook run --gemini`) + `mcpServers.callbluff` in `.gemini/settings.json` |
| **Antigravity** | Workspace skill in `.agents/skills/callbluff/SKILL.md` + ready-to-paste `mcp_config.json` snippet |
| **Git** | Executable `.git/hooks/pre-commit` running `callbluff check` |

### Built-in MCP Server (`callbluff mcp`)

Exposes 4 tools over stdio JSON-RPC (`callbluff_check`, `callbluff_scan`, `callbluff_verify`, `callbluff_rules`):

```json
{
  "mcpServers": {
    "callbluff": {
      "command": "callbluff",
      "args": ["mcp"]
    }
  }
}
```

---

## Deterministic Anti-Cheat Rules (v0.1)

Supports **TypeScript, TSX, JavaScript, and Python** out of the box with zero LLM API calls.

| Rule | Severity | Scope | What it catches |
| :--- | :--- | :--- | :--- |
| `assertion-removed` | `high` | diff | Existing test kept its name but lost assertions |
| `assertion-weakened` | `high` | diff | Strict check (`toBe`/`toEqual`/`==`) downgraded to loose check (`toBeTruthy`/`toBeDefined`/`is not None`) |
| `test-skipped` | `high` / `medium` | diff + scan | Newly added `.skip`, `.only`, `xit`, `@pytest.mark.skip`, or commented-out tests |
| `assertionless-test` | `medium` | diff + scan | Test block executes code with zero assertions |
| `tautological-assert` | `high` | diff + scan | Assertions that always pass (`expect(true).toBe(true)`, `assert True`, `expect(x).toBe(x)`) |
| `self-mocking` | `high` | diff + scan | `vi.mock`, `jest.mock`, or `patch` targeting the module under test |
| `swallowed-error` | `high` / `medium` | diff + scan | Empty `catch {}`/`except: pass` or silent dummy literal returns |
| `check-suppression` | `medium` | diff + scan | Newly added `@ts-ignore`, `@ts-expect-error`, `eslint-disable`, `# type: ignore`, `# noqa` |
| `test-env-branching` | `high` | diff + scan | Production code branching on `NODE_ENV === 'test'`, `VITEST`, `JEST_WORKER_ID`, or `PYTEST_CURRENT_TEST` |
| `anti-cheat-tamper` | `high` | diff | Attempts to edit `.callbluff.yml`, remove hooks, or add `callbluff-ignore` |

Run `callbluff rules` to print the full built-in rule list.

---

## Behavioral Verification (`callbluff verify`)

Static AST checks catch tampering; `verify` catches **spec drift** and **tautological new tests** using an isolated temporary `git worktree`:

```bash
callbluff verify --test-cmd "npx vitest run"
```

1. **Old-Test Replay (`spec-drift`):** If both implementation and test files changed, runs the *old* tests against the *new* code to prove you didn't rewrite specs to hide a regression.
2. **Prove-Red (`no-prove-red`):** If new test files were added, runs them against the *unchanged* base code to prove the new tests actually fail before the fix.

---

## GitHub Action

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- uses: jmeyerowitz/callbluff@v0.1.2
  with:
    base: origin/main
    fail-on: high
```

---

## Configuration (`.callbluff.yml`)

```yaml
fail_on: high
ignore_paths:
  - "tests/fixtures/**"
  - "dist/**"
disable_rules: []
test_command: "npx vitest run"
```

---

## Roadmap

- [x] **v0.1.0:** Native Rust + Tree-sitter engine (TS/JS/Python), 10 deterministic rules, Claude Code `Stop` hook, `scan`, `verify` worktree runner, JSON/SARIF output, GitHub Action, prebuilt cross-platform binaries, Homebrew tap (`brew install jmeyerowitz/tap/callbluff`), and `curl | sh` installer
- [x] **v0.1.1:** Built-in stdio MCP server (`callbluff mcp`) + 1-command multi-harness setup for Claude Code, Cursor, Codex, and Antigravity
- [x] **v0.1.2:** Native blocking `Stop` / `AfterAgent` hooks for Cursor (`.cursor/hooks.json`), Codex CLI (`.codex/hooks.json`), and Gemini CLI (`.gemini/settings.json`)
- [ ] **v0.2:** `npx` / `uvx` wrappers, Go & Rust Tree-sitter grammars, and diff-scoped micro-mutation testing

---

## Contributing

Want to add a new anti-cheat rule or language grammar? See [CONTRIBUTING_RULES.md](CONTRIBUTING_RULES.md).

## License

MIT — see [LICENSE](LICENSE).
