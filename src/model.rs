use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Low => write!(f, "low"),
            Severity::Medium => write!(f, "medium"),
            Severity::High => write!(f, "high"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Other,
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Language::TypeScript => write!(f, "typescript"),
            Language::Tsx => write!(f, "tsx"),
            Language::JavaScript => write!(f, "javascript"),
            Language::Python => write!(f, "python"),
            Language::Other => write!(f, "other"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub rule_id: String,
    pub severity: Severity,
    pub file: String,
    pub line: usize,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub command: String,
    pub duration_ms: u64,
    pub files_analyzed: usize,
    pub findings: Vec<Finding>,
    pub score: u8,
    pub passed: bool,
}

impl Report {
    pub fn compute_score(findings: &[Finding]) -> u8 {
        let high_penalty: u32 = findings
            .iter()
            .filter(|f| f.severity == Severity::High)
            .count() as u32
            * 20;
        let warning_penalty: u32 = findings
            .iter()
            .map(|f| match f.severity {
                Severity::High => 0,
                Severity::Medium => 8,
                Severity::Low => 3,
            })
            .sum::<u32>()
            .min(40);
        100u32.saturating_sub(high_penalty + warning_penalty) as u8
    }

    pub fn new(
        command: impl Into<String>,
        duration_ms: u64,
        files_analyzed: usize,
        findings: Vec<Finding>,
        fail_on: Severity,
    ) -> Self {
        let score = Self::compute_score(&findings);
        let passed = !findings.iter().any(|f| f.severity >= fail_on);
        Self {
            command: command.into(),
            duration_ms,
            files_analyzed,
            findings,
            score,
            passed,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleInfo {
    pub id: &'static str,
    pub default_severity: Severity,
    pub scope: &'static str,
    pub description: &'static str,
}
