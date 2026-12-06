use anyhow::Result;
use callbluff::config::Config;
use callbluff::git::find_repo_root;
use callbluff::hook::{
    init_harness_hooks, run_antigravity_hook, run_claude_hook, run_cursor_hook, run_gemini_hook,
    HookTargets,
};
use callbluff::mcp::serve_stdio;
use callbluff::model::Severity;
use callbluff::reporter::{self, OutputFormat};
use callbluff::rules::all_rules;
use callbluff::setup::{format_setup_plan, plan_setup, run_setup, SetupOptions};
use callbluff::verify::run_verify;
use callbluff::{run_check, run_scan};
use clap::{Parser, Subcommand};
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "callbluff",
    version,
    about = "Deterministic anti-cheat in Rust for AI coding agents"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Analyze git diff for test tampering, weakened assertions, and silent error swallowing
    Check {
        /// Optional git base ref (e.g. main, origin/main). Defaults to comparing against HEAD.
        base: Option<String>,
        /// Output format
        #[arg(long, value_enum, default_value_t = OutputFormat::Pretty)]
        format: OutputFormat,
        /// Minimum severity to fail with exit code 1
        #[arg(long, value_enum)]
        fail_on: Option<Severity>,
    },
    /// Scan an entire directory/repo for existing AI testing shortcuts
    Scan {
        /// Directory to scan (defaults to current directory)
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Output format
        #[arg(long, value_enum, default_value_t = OutputFormat::Pretty)]
        format: OutputFormat,
        /// Minimum severity to fail with exit code 1
        #[arg(long, value_enum)]
        fail_on: Option<Severity>,
    },
    /// Run deterministic Old-Test Replay and Prove-Red checks in a temporary git worktree
    Verify {
        /// Optional git base ref (defaults to HEAD)
        base: Option<String>,
        /// Explicit test command to run (e.g. "npx vitest run" or "pytest")
        #[arg(long)]
        test_cmd: Option<String>,
        /// Output format
        #[arg(long, value_enum, default_value_t = OutputFormat::Pretty)]
        format: OutputFormat,
    },
    /// Configure callbluff globally for detected AI tools (shows exact changes before writing)
    Setup {
        /// Remove global callbluff hooks, skills, and MCP entries
        #[arg(long)]
        uninstall: bool,
        /// Pre-configure all supported AI tools even if their config directory doesn't exist yet
        #[arg(long)]
        all: bool,
        /// Preview exact files that would be created or modified without changing anything
        #[arg(long)]
        dry_run: bool,
        /// Apply changes without prompting for confirmation
        #[arg(short = 'y', long)]
        yes: bool,
        /// Configure Antigravity only (~/.gemini/config/)
        #[arg(long)]
        antigravity: bool,
        /// Configure Claude Code only (~/.claude/settings.json)
        #[arg(long)]
        claude: bool,
        /// Configure Cursor only (~/.cursor/)
        #[arg(long)]
        cursor: bool,
        /// Configure OpenAI Codex CLI only (~/.codex/)
        #[arg(long)]
        codex: bool,
        /// Configure Gemini CLI only (~/.gemini/settings.json)
        #[arg(long)]
        gemini: bool,
    },
    /// Manage AI harness hooks, rules, and MCP configs (Claude Code, Cursor, Codex, Gemini CLI, Antigravity)
    Hook {
        #[command(subcommand)]
        action: HookAction,
    },
    /// Start the built-in stdio MCP server (for Claude Code, Cursor, Codex, Antigravity)
    Mcp,
    /// List all built-in deterministic anti-cheat rules
    Rules,
}

#[derive(Subcommand)]
enum HookAction {
    /// Install hooks, rules, and MCP configs for your AI coding harness
    Init {
        /// Install Claude Code Stop hook (.claude/settings.json) and MCP (.mcp.json)
        #[arg(long)]
        claude: bool,
        /// Install Cursor stop hook (.cursor/hooks.json), MCP (.cursor/mcp.json), and rule (.cursor/rules/callbluff.mdc)
        #[arg(long)]
        cursor: bool,
        /// Install OpenAI Codex Stop hook (.codex/hooks.json), MCP (.codex/config.toml), and AGENTS.md rule
        #[arg(long)]
        codex: bool,
        /// Install Gemini CLI AfterAgent hook and MCP (.gemini/settings.json)
        #[arg(long)]
        gemini: bool,
        /// Install Antigravity workspace skill (.agents/skills/callbluff/SKILL.md)
        #[arg(long)]
        antigravity: bool,
        /// Install Git pre-commit hook in .git/hooks/pre-commit
        #[arg(long)]
        pre_commit: bool,
        /// Install all harnesses (Claude Code, Cursor, Codex, Gemini CLI, Antigravity, and pre-commit)
        #[arg(long)]
        all: bool,
    },
    /// Run as a Stop / AfterAgent hook (exits 2 on stderr, or outputs Gemini/Cursor/Antigravity JSON)
    Run {
        /// Maximum consecutive blocks per session before allowing stop
        #[arg(long, default_value_t = 2)]
        max_blocks: usize,
        /// Output Gemini CLI AfterAgent JSON decision on stdout
        #[arg(long)]
        gemini: bool,
        /// Output Antigravity Stop hook JSON decision on stdout
        #[arg(long)]
        antigravity: bool,
        /// Output Cursor stop hook followup_message JSON on stdout
        #[arg(long)]
        cursor: bool,
    },
}

fn main() -> ExitCode {
    match dispatch() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("callbluff error: {err:#}");
            ExitCode::from(1)
        }
    }
}

fn dispatch() -> Result<ExitCode> {
    let cli = Cli::parse();
    let cwd = std::env::current_dir()?;

    match cli.command {
        Commands::Check {
            base,
            format,
            fail_on,
        } => {
            let repo_root = find_repo_root(&cwd)?;
            let config = Config::load(&repo_root)?;
            let report = run_check(&repo_root, base.as_deref(), fail_on, &config)?;
            print!("{}", reporter::render(&report, format)?);
            Ok(if report.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Commands::Scan {
            path,
            format,
            fail_on,
        } => {
            let target = if path.is_absolute() {
                path
            } else {
                cwd.join(path)
            };
            let config_root = find_repo_root(&target).unwrap_or_else(|_| target.clone());
            let config = Config::load(&config_root)?;
            let report = run_scan(&target, fail_on, &config)?;
            print!("{}", reporter::render(&report, format)?);
            Ok(if report.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Commands::Verify {
            base,
            test_cmd,
            format,
        } => {
            let repo_root = find_repo_root(&cwd)?;
            let config = Config::load(&repo_root)?;
            let report = run_verify(&repo_root, base.as_deref(), test_cmd.as_deref(), &config)?;
            print!("{}", reporter::render(&report, format)?);
            Ok(if report.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Commands::Setup {
            uninstall,
            all,
            dry_run,
            yes,
            antigravity,
            claude,
            cursor,
            codex,
            gemini,
        } => {
            let opts = SetupOptions {
                uninstall,
                all,
                dry_run,
                antigravity,
                claude,
                cursor,
                codex,
                gemini,
                home_override: None,
                bin_override: None,
            };

            if dry_run {
                for m in run_setup(&opts)? {
                    println!("{m}");
                }
                return Ok(ExitCode::SUCCESS);
            }

            let plan = plan_setup(&opts)?;
            if plan.tools.is_empty() {
                for line in format_setup_plan(&plan) {
                    println!("{line}");
                }
                return Ok(ExitCode::SUCCESS);
            }

            if !yes && io::stdin().is_terminal() {
                for line in format_setup_plan(&plan) {
                    println!("{line}");
                }
                println!();
                print!("Apply these changes? [y/N]: ");
                io::stdout().flush()?;
                let mut answer = String::new();
                io::stdin().read_line(&mut answer)?;
                let norm = answer.trim().to_ascii_lowercase();
                if norm != "y" && norm != "yes" {
                    println!("Cancelled — no files were changed.");
                    return Ok(ExitCode::SUCCESS);
                }
                println!();
            }

            let msgs = run_setup(&opts)?;
            for m in msgs {
                println!("{m}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Hook { action } => match action {
            HookAction::Init {
                claude,
                cursor,
                codex,
                gemini,
                antigravity,
                pre_commit,
                all,
            } => {
                let repo_root = find_repo_root(&cwd).unwrap_or(cwd);
                let targets = if all {
                    HookTargets {
                        claude: true,
                        cursor: true,
                        codex: true,
                        gemini: true,
                        antigravity: true,
                        pre_commit: true,
                    }
                } else {
                    HookTargets {
                        claude,
                        cursor,
                        codex,
                        gemini,
                        antigravity,
                        pre_commit,
                    }
                };
                let msgs = init_harness_hooks(&repo_root, targets)?;
                for m in msgs {
                    println!("{m}");
                }
                Ok(ExitCode::SUCCESS)
            }
            HookAction::Run {
                max_blocks,
                gemini,
                antigravity,
                cursor,
            } => {
                if antigravity {
                    let payload = run_antigravity_hook(&cwd, max_blocks)?;
                    println!("{payload}");
                    Ok(ExitCode::SUCCESS)
                } else if cursor {
                    let payload = run_cursor_hook(&cwd, max_blocks)?;
                    println!("{payload}");
                    Ok(ExitCode::SUCCESS)
                } else if gemini {
                    let payload = run_gemini_hook(&cwd, max_blocks)?;
                    println!("{payload}");
                    Ok(ExitCode::SUCCESS)
                } else {
                    let code = run_claude_hook(&cwd, max_blocks)?;
                    Ok(ExitCode::from(code as u8))
                }
            }
        },
        Commands::Mcp => {
            serve_stdio(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Rules => {
            println!("Built-in callbluff rules:\n");
            for r in all_rules() {
                println!(
                    "  {:<22} {:<8} [{:<11}] {}",
                    r.id, r.default_severity, r.scope, r.description
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}
