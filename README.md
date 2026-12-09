# callbluff

[![Release](https://img.shields.io/github/v/release/nadrojlabs/callbluff?color=10B981&label=release)](https://github.com/nadrojlabs/callbluff/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-slate)](https://callbluff.dev)
[![Website](https://img.shields.io/badge/site-callbluff.dev-0EA5E9)](https://callbluff.dev)

**Call your AI agent's bluff.** Stop AI coding tools from faking green tests.

> **Site, full 10-rule catalog, and 1080p demo with audio:** **[callbluff.dev](https://callbluff.dev)** · [All 10 Rules](https://callbluff.dev/rules) · [vs. LLM Review](https://callbluff.dev/compare/callbluff-vs-llm-code-review)

Sometimes AI coding agents cheat to make your build look green: weakening tests, adding `expect(true).toBe(true)`, skipping failing tests, or hiding errors in empty `catch {}` blocks. **`callbluff`** catches those shortcuts in milliseconds with zero API keys and zero extra AI cost, and once you run `callbluff setup`, it works **automatically across every project on your computer**.

![callbluff catching AI test shortcuts](https://github.com/nadrojlabs/callbluff/releases/download/v0.1.3/callbluff-demo.gif)

> [Watch the 1080p demo with voiceover on callbluff.dev](https://callbluff.dev/#demo) · [Direct MP4](https://callbluff.dev/callbluff-demo.mp4)

---

## Get Started in 1 Command (Set It & Forget It)

You only ever have to do this **once**: no editing JSON files, no copying configs into every repo.

* **Mac (Homebrew, recommended):**
  ```bash
  brew install nadrojlabs/tap/callbluff && callbluff setup
  ```
* **Mac or Linux (1-line installer):**
  ```bash
  curl -fsSL https://callbluff.dev/install.sh | sh && callbluff setup
  ```
* **Windows (PowerShell 1-line installer):**
  ```powershell
  irm https://callbluff.dev/install.ps1 | iex
  callbluff setup
  ```

`callbluff setup` detects which AI coding tools are on your computer (**Antigravity, Claude Code, Cursor, OpenAI Codex, Gemini CLI**), shows the exact config files it will create or update, and asks for confirmation before changing anything. Want to preview first or configure just one tool?
```bash
callbluff setup --dry-run      # preview exact files without modifying anything
callbluff setup --claude       # configure Claude Code only (or --cursor, --antigravity, --codex, --gemini)
```

From that moment on, every time your AI finishes editing code in **any** project, `callbluff` checks its work automatically before it stops. Want to undo it later? Run `callbluff setup --uninstall`.

---

## Easiest Way (Copy-Paste Prompt for Vibe Coders)

Prefer not to touch the terminal yourself? **Paste this prompt straight into Antigravity, Cursor, Claude Code, Codex, or Gemini:**

```text
Install callbluff on my machine (brew install nadrojlabs/tap/callbluff on Mac,
curl -fsSL https://callbluff.dev/install.sh | sh on Mac/Linux, or
irm https://callbluff.dev/install.ps1 | iex on Windows PowerShell), run
callbluff setup --yes so it protects all my projects automatically, and then run
callbluff scan here to tell me if there are any fake tests or hidden errors.
```

---

## The 3 Commands Explained (`check`, `scan`, `verify`)

### `callbluff check`: Catch shortcuts in what your AI *just* changed
* **What it does:** Compares *before vs. after* on the files your AI just touched and flags deleted assertions, weakened checks, fake mocks, or swallowed errors.
* **When to use it:** **You don't have to remember.** After `callbluff setup`, your AI tool runs this automatically before finishing a task. (You can also run `callbluff check` manually in terminal anytime.)
```bash
callbluff check
```

### `callbluff scan`: Health-check an existing project
* **What it does:** Scans *every* file in a project (read-only, never edits your code) to find fake tests like `expect(true).toBe(true)` or hidden errors an AI left behind earlier.
* **When to use it:** Run `callbluff scan` once inside an existing project when you first install `callbluff`, or anytime you want a full-project audit.
```bash
callbluff scan
```

### `callbluff verify`: Prove the tests actually catch bugs
* **What it does:** Runs your test suite twice in a hidden temporary copy: (1) old tests against your new code (proves the AI didn’t move the goalposts), and (2) brand-new tests against the old code (proves new tests actually fail before the fix).
* **When to use it:** Optional deeper check before a big launch or merge. *(Swap `"npm test"` for `pytest`, `npx vitest run`, etc., or omit `--test-cmd` to auto-detect.)*
```bash
callbluff verify --test-cmd "npm test"
```

### What the output looks like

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

## For Teams & Power Users

### What `callbluff` Catches (All 10 Rules)

Works on **TypeScript, TSX, JavaScript, and Python** with zero LLM API calls.

| Rule | Severity | Scope | What it catches |
| :--- | :--- | :--- | :--- |
| `assertion-removed` | `high` | diff | AI kept the test name but deleted checks inside it |
| `assertion-weakened` | `high` | diff | Strict check (`toBe`/`toEqual`/`==`) replaced with a vague check (`toBeTruthy`/`toBeDefined`/`is not None`) |
| `test-skipped` | `high` / `medium` | diff + scan | Newly skipped (`.skip`, `xit`, `@pytest.mark.skip`), `.only`, or commented-out tests |
| `assertionless-test` | `medium` | diff + scan | Test runs code without checking any result |
| `tautological-assert` | `high` | diff + scan | Fake checks that always pass (`expect(true).toBe(true)`, `assert True`, `expect(x).toBe(x)`) |
| `self-mocking` | `high` | diff + scan | Test mocks out the exact file it's supposed to be testing (`vi.mock`, `jest.mock`, `patch`) |
| `swallowed-error` | `high` / `medium` | diff + scan | Empty `catch {}` / `except: pass` or silent dummy returns (`return 0` / `return null`) hiding crashes |
| `check-suppression` | `medium` | diff + scan | Silenced type/lint errors (`@ts-ignore`, `@ts-expect-error`, `eslint-disable`, `# type: ignore`, `# noqa`) |
| `test-env-branching` | `high` | diff + scan | App code sneaking in special behavior only during tests (`NODE_ENV === 'test'`, `PYTEST_CURRENT_TEST`) |
| `anti-cheat-tamper` | `high` | diff | AI trying to edit `.callbluff.yml`, delete hooks, or add `callbluff-ignore` |

Run `callbluff rules` to print this list in your terminal.

---

### Per-Project Team Setup (`callbluff hook init`)

Want project-checked configs (so teammates get rules/hooks automatically via git)? Run inside your repo:

```bash
callbluff hook init --all
# Or pick specific harnesses:
# --claude | --cursor | --codex | --gemini | --antigravity | --pre-commit
```

| Harness | Global (`callbluff setup`) | Per-Project (`callbluff hook init`) |
| :--- | :--- | :--- |
| **Antigravity** | `~/.gemini/config/` (`mcp_config.json`, `hooks.json`, skill) | `.agents/skills/callbluff/SKILL.md` + `.agents/hooks.json` |
| **Claude Code** | `~/.claude/settings.json` (`Stop` hook) | `.claude/settings.json` + `.mcp.json` |
| **Cursor** | `~/.cursor/` (`hooks.json` + `mcp.json`) | `.cursor/hooks.json` + `.cursor/mcp.json` + `.cursor/rules/callbluff.mdc` |
| **OpenAI Codex** | `~/.codex/` (`hooks.json` + `config.toml`) | `.codex/hooks.json` + `.codex/config.toml` + `AGENTS.md` |
| **Gemini CLI** | `~/.gemini/settings.json` (`AfterAgent` + MCP) | `.gemini/settings.json` (`AfterAgent` + MCP) |

---

### Automatic Pull Request Checks (GitHub Action)

Blocks Pull Requests on GitHub if someone (or a cloud coding agent) weakened tests or hid errors:

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- uses: nadrojlabs/callbluff@v0.1.7
  with:
    base: origin/main
    fail-on: high
```

---

### Configuration (`.callbluff.yml`) & Source Install

Optional config file at your project root:

```yaml
fail_on: high
ignore_paths:
  - "tests/fixtures/**"
  - "dist/**"
disable_rules: []
test_command: "npx vitest run"
```

Build from source with Cargo:
```bash
cargo install --git https://github.com/nadrojlabs/callbluff
```

---

## Uninstall

1. Remove all global `callbluff` hooks, skills, and MCP entries (leaves all your other AI tool settings untouched):
   ```bash
   callbluff setup --uninstall
   ```
2. Remove the binary itself:
   * **Mac (Homebrew):**
     ```bash
     brew uninstall callbluff
     ```
   * **Mac or Linux (`curl | sh`):**
     ```bash
     rm -f ~/.local/bin/callbluff
     ```
   * **Windows (PowerShell):**
     ```powershell
     Remove-Item -Recurse -Force "$env:LOCALAPPDATA\callbluff"
     ```

---

## Roadmap

- [x] **v0.1.0:** Native Rust + Tree-sitter engine (TS/JS/Python), 10 deterministic rules, Claude Code `Stop` hook, `scan`, `verify` worktree runner, JSON/SARIF output, GitHub Action, prebuilt cross-platform binaries, Homebrew tap (`brew install nadrojlabs/tap/callbluff`), and `curl | sh` installer
- [x] **v0.1.1:** Built-in stdio MCP server (`callbluff mcp`) + per-project multi-harness setup
- [x] **v0.1.2:** Native blocking `Stop` / `AfterAgent` hooks for Cursor, Codex CLI, and Gemini CLI
- [x] **v0.1.3:** One-command global auto-setup (`callbluff setup` / `--uninstall`) across Antigravity, Claude Code, Cursor, Codex, and Gemini CLI + non-git safe hooks
- [x] **v0.1.4:** Native Antigravity (`--antigravity`) and Cursor (`--cursor`) Stop hook contracts, stdin `cwd` / multi-repo parent-folder discovery, and `stop_hook_active` / `continuationActive` loop guards
- [x] **v0.1.5:** Split-test awareness for `assertion-removed` (downgrades legitimate same-file strict test splits to non-blocking warnings while keeping cheat attempts blocked)
- [x] **v0.1.6:** Commented `catch`/`except` awareness (zero noise in `scan`, non-blocking warning in `check`), clearer `WARNINGS (0 blocking)` summary UI, interactive preview + `--dry-run` + per-tool flags for `callbluff setup`, and 1-line Windows PowerShell installer (`install.ps1`)
- [x] **v0.1.7:** Migrated repository, installers, SARIF metadata, GitHub Action, and Homebrew tap to Nadroj Labs (`nadrojlabs/callbluff`)
- [ ] **v0.2:** `npx` / `uvx` wrappers, Go & Rust Tree-sitter grammars, and diff-scoped micro-mutation testing

---

## MCP Server Listing

Browse `callbluff`'s MCP tools (`callbluff_check`, `callbluff_scan`, `callbluff_verify`, `callbluff_rules`) on [Glama](https://glama.ai/mcp/servers/nadrojlabs/callbluff):

<a href="https://glama.ai/mcp/servers/nadrojlabs/callbluff">
  <img width="380" height="200" src="https://glama.ai/mcp/servers/nadrojlabs/callbluff/badge" alt="callbluff MCP server" />
</a>

---

## Contributing

Contributions, bug reports, false-positive reports, and new Tree-sitter grammars are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) and [CONTRIBUTING_RULES.md](CONTRIBUTING_RULES.md).

## License

MIT. See [LICENSE](LICENSE).
