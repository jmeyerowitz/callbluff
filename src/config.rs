use crate::model::Severity;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub ignore_paths: Vec<String>,
    #[serde(default)]
    pub disable_rules: Vec<String>,
    #[serde(default = "default_fail_on")]
    pub fail_on: Severity,
    #[serde(default)]
    pub test_command: Option<String>,
}

fn default_fail_on() -> Severity {
    Severity::High
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ignore_paths: Vec::new(),
            disable_rules: Vec::new(),
            fail_on: Severity::High,
            test_command: None,
        }
    }
}

impl Config {
    pub fn load(repo_root: &Path) -> Result<Self> {
        for filename in [".callbluff.yml", ".callbluff.yaml"] {
            let path = repo_root.join(filename);
            if path.is_file() {
                let raw = fs::read_to_string(&path)
                    .with_context(|| format!("Failed to read {}", path.display()))?;
                if raw.trim().is_empty() {
                    return Ok(Self::default());
                }
                let cfg: Config = serde_yaml::from_str(&raw)
                    .with_context(|| format!("Failed to parse {}", path.display()))?;
                return Ok(cfg);
            }
        }
        Ok(Self::default())
    }

    pub fn is_rule_enabled(&self, rule_id: &str) -> bool {
        !self.disable_rules.iter().any(|r| r == rule_id)
    }

    pub fn is_path_ignored(&self, rel_path: &str) -> bool {
        let normalized = rel_path.replace('\\', "/");
        self.ignore_paths
            .iter()
            .any(|pattern| glob_match(pattern, &normalized))
    }
}

fn glob_match(pattern: &str, path: &str) -> bool {
    let pat = pattern.trim().trim_start_matches("./").replace('\\', "/");
    if pat.is_empty() {
        return false;
    }
    if let Some(prefix) = pat.strip_suffix("/**") {
        return path == prefix || path.starts_with(&format!("{prefix}/"));
    }
    if pat.ends_with('/') {
        return path.starts_with(&pat);
    }
    wildcard_match(pat.as_bytes(), path.as_bytes())
}

fn wildcard_match(pat: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);

    while t < text.len() {
        if p + 1 < pat.len() && pat[p] == b'*' && pat[p + 1] == b'*' {
            while p < pat.len() && pat[p] == b'*' {
                p += 1;
            }
            if p < pat.len() && pat[p] == b'/' {
                p += 1;
            }
            star_p = Some(p);
            star_t = t;
        } else if p < pat.len() && (pat[p] == b'?' || pat[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pat.len() && pat[p] == b'*' {
            star_p = Some(p);
            star_t = t;
            p += 1;
        } else if let Some(sp) = star_p {
            p = sp;
            star_t += 1;
            t = star_t;
        } else {
            return false;
        }
    }

    while p < pat.len() && (pat[p] == b'*' || pat[p] == b'/') {
        p += 1;
    }
    p == pat.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matching_works() {
        let cfg = Config {
            ignore_paths: vec![
                "dist/**".into(),
                "tests/fixtures/*".into(),
                "*.generated.ts".into(),
            ],
            ..Default::default()
        };
        assert!(cfg.is_path_ignored("dist/index.js"));
        assert!(cfg.is_path_ignored("tests/fixtures/bad.ts"));
        assert!(cfg.is_path_ignored("src/api.generated.ts"));
        assert!(!cfg.is_path_ignored("src/billing.ts"));
    }
}
