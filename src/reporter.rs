use crate::model::{Report, Severity};
use anyhow::Result;
use clap::ValueEnum;
use owo_colors::OwoColorize;
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Pretty,
    Json,
    Sarif,
    Hook,
}

pub fn render(report: &Report, format: OutputFormat) -> Result<String> {
    match format {
        OutputFormat::Pretty => Ok(render_pretty(report)),
        OutputFormat::Json => Ok(serde_json::to_string_pretty(report)?),
        OutputFormat::Sarif => render_sarif(report),
        OutputFormat::Hook => Ok(render_hook(report)),
    }
}

pub fn render_pretty(report: &Report) -> String {
    let mut out = String::new();

    if report.findings.is_empty() {
        out.push_str(&format!(
            "{} — No bluffs detected ({} files, {}ms)\n",
            "✓ CLEAN".green().bold(),
            report.files_analyzed,
            report.duration_ms
        ));
    } else if report.passed {
        out.push_str(&format!(
            "{} — {} warning(s) below fail threshold ({} files, {}ms)\n\n",
            "! WARNINGS".yellow().bold(),
            report.findings.len(),
            report.files_analyzed,
            report.duration_ms
        ));
    } else {
        out.push_str(&format!(
            "{} — {} shortcut{} blocked ({}ms)\n\n",
            "✗ BLUFF CALLED".red().bold(),
            report.findings.len(),
            if report.findings.len() == 1 { "" } else { "s" },
            report.duration_ms
        ));
    }

    for (idx, f) in report.findings.iter().enumerate() {
        let sev_badge = match f.severity {
            Severity::High => "[high]".red().bold().to_string(),
            Severity::Medium => "[medium]".yellow().bold().to_string(),
            Severity::Low => "[low]".blue().to_string(),
        };
        out.push_str(&format!(
            "{}. [{}] {}:{} {}\n",
            idx + 1,
            f.rule_id.cyan().bold(),
            f.file.bold(),
            f.line,
            sev_badge
        ));
        out.push_str(&format!("   {}\n", f.message));
        if let Some(ref before) = f.before {
            out.push_str(&format!("   {} {}\n", "-".red(), before.red()));
        }
        if let Some(ref after) = f.after {
            out.push_str(&format!("   {} {}\n", "+".green(), after.green()));
        }
        if let Some(ref detail) = f.detail {
            out.push_str(&format!("   {}\n", detail.dimmed()));
        }
        out.push('\n');
    }

    let high = report
        .findings
        .iter()
        .filter(|f| f.severity == Severity::High)
        .count();
    let med = report
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Medium)
        .count();
    let low = report
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Low)
        .count();

    let raw_status = if report.passed {
        format!("PASSED ({}/100)", report.score)
    } else {
        format!("BLOCKED ({}/100)", report.score)
    };
    let padded_status = format!("{raw_status:<17}");
    let status_text = if report.passed {
        padded_status.green().bold().to_string()
    } else {
        padded_status.red().bold().to_string()
    };

    out.push_str(&format!(
        "┌──────────────────────────────────────────────────┐\n\
         │ callbluff {:<8} │ Integrity: {} │\n\
         │ Files: {:<4}  High: {:<3}  Med: {:<3}  Low: {:<3}  {:>4}ms │\n\
         └──────────────────────────────────────────────────┘\n",
        report.command, status_text, report.files_analyzed, high, med, low, report.duration_ms
    ));

    out
}

pub fn render_hook(report: &Report) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "✗ CALLBLUFF BLOCKED COMPLETION — {} shortcut(s) detected ({}ms)\n\n",
        report.findings.len(),
        report.duration_ms
    ));
    for (idx, f) in report.findings.iter().enumerate() {
        out.push_str(&format!(
            "{}. [{}] {}:{} ({})\n   {}\n",
            idx + 1,
            f.rule_id,
            f.file,
            f.line,
            f.severity,
            f.message
        ));
        if let Some(ref before) = f.before {
            out.push_str(&format!("   - {before}\n"));
        }
        if let Some(ref after) = f.after {
            out.push_str(&format!("   + {after}\n"));
        }
    }
    out.push_str(
        "\nFix the root cause in the implementation and restore full test assertions before finishing.",
    );
    out
}

pub fn render_sarif(report: &Report) -> Result<String> {
    let results: Vec<_> = report
        .findings
        .iter()
        .map(|f| {
            let level = match f.severity {
                Severity::High => "error",
                Severity::Medium => "warning",
                Severity::Low => "note",
            };
            json!({
                "ruleId": f.rule_id,
                "level": level,
                "message": { "text": f.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.file },
                        "region": { "startLine": f.line.max(1) }
                    }
                }]
            })
        })
        .collect();

    let sarif = json!({
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "callbluff",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/jmeyerowitz/callbluff"
                }
            },
            "results": results
        }]
    });

    Ok(serde_json::to_string_pretty(&sarif)?)
}
