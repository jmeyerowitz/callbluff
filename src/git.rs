use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStatus {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone)]
pub struct DiffFile {
    pub path: String,
    pub status: DiffStatus,
    pub old_content: Option<String>,
    pub new_content: Option<String>,
    pub added_lines: HashSet<usize>,
    pub removed_lines: HashSet<usize>,
    pub patch_text: String,
}

pub fn find_repo_root(start: &Path) -> Result<PathBuf> {
    let dir = if start.is_file() {
        start.parent().unwrap_or(start)
    } else {
        start
    };
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("Failed to execute git")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "Not a git repository ({}): {}",
            dir.display(),
            stderr.trim()
        );
    }

    let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(PathBuf::from(root))
}

pub fn has_uncommitted_changes(repo_root: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["status", "--porcelain"])
        .output()
        .map(|o| o.status.success() && !o.stdout.is_empty())
        .unwrap_or(false)
}

pub fn has_head_commit(repo_root: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["rev-parse", "--verify", "HEAD"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn resolve_base_ref(repo_root: &Path, base_ref: Option<&str>) -> Result<Option<String>> {
    match base_ref {
        Some(base) => {
            let verify = Command::new("git")
                .arg("-C")
                .arg(repo_root)
                .args(["rev-parse", "--verify", base])
                .output()
                .context("Failed to verify git base ref")?;
            if !verify.status.success() {
                bail!("Git ref '{}' does not exist", base);
            }

            if has_head_commit(repo_root) {
                let mb = Command::new("git")
                    .arg("-C")
                    .arg(repo_root)
                    .args(["merge-base", base, "HEAD"])
                    .output();
                if let Ok(out) = mb {
                    if out.status.success() {
                        let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        if !sha.is_empty() {
                            return Ok(Some(sha));
                        }
                    }
                }
            }
            Ok(Some(base.to_string()))
        }
        None => {
            if has_head_commit(repo_root) {
                Ok(Some("HEAD".to_string()))
            } else {
                Ok(None)
            }
        }
    }
}

pub fn get_diff_files(repo_root: &Path, base_ref: Option<&str>) -> Result<Vec<DiffFile>> {
    let resolved_base = resolve_base_ref(repo_root, base_ref)?;
    let mut entries: BTreeMap<String, DiffStatus> = BTreeMap::new();

    if let Some(ref base) = resolved_base {
        let out = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .args(["diff", "--name-status", "--no-renames", base])
            .output()
            .context("Failed to run git diff --name-status")?;
        if !out.status.success() {
            bail!(
                "git diff failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.trim().is_empty() {
                continue;
            }
            let mut parts = line.splitn(2, '\t');
            let code = parts.next().unwrap_or("");
            let path = parts.next().unwrap_or("").trim();
            if path.is_empty() {
                continue;
            }
            let status = match code.chars().next() {
                Some('A') => DiffStatus::Added,
                Some('D') => DiffStatus::Deleted,
                _ => DiffStatus::Modified,
            };
            entries.insert(path.to_string(), status);
        }
    } else {
        // Repo has no commits yet: include staged files.
        let out = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .args(["ls-files"])
            .output()
            .context("Failed to run git ls-files")?;
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let p = line.trim();
                if !p.is_empty() {
                    entries.insert(p.to_string(), DiffStatus::Added);
                }
            }
        }
    }

    // Also include untracked, non-ignored files so newly created files are caught immediately.
    let untracked = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["ls-files", "--others", "--exclude-standard"])
        .output()
        .context("Failed to list untracked files")?;
    if untracked.status.success() {
        for line in String::from_utf8_lossy(&untracked.stdout).lines() {
            let p = line.trim();
            if !p.is_empty() {
                entries.entry(p.to_string()).or_insert(DiffStatus::Added);
            }
        }
    }

    let mut files = Vec::with_capacity(entries.len());
    for (path, status) in entries {
        let old_content = match (&resolved_base, status) {
            (Some(base), DiffStatus::Modified | DiffStatus::Deleted) => {
                git_show_file(repo_root, base, &path)
            }
            _ => None,
        };

        let disk_path = repo_root.join(&path);
        let new_content = match status {
            DiffStatus::Deleted => None,
            DiffStatus::Added | DiffStatus::Modified => fs::read_to_string(&disk_path).ok(),
        };

        let (added_lines, removed_lines, patch_text) = match (&resolved_base, status) {
            (Some(base), DiffStatus::Modified) => git_diff_hunks(repo_root, base, &path),
            (_, DiffStatus::Added) => {
                let line_count = new_content.as_ref().map(|s| s.lines().count()).unwrap_or(0);
                let added: HashSet<usize> = (1..=line_count).collect();
                let patch = new_content
                    .as_ref()
                    .map(|s| {
                        s.lines()
                            .map(|l| format!("+{l}"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                (added, HashSet::new(), patch)
            }
            (Some(base), DiffStatus::Deleted) => git_diff_hunks(repo_root, base, &path),
            (None, DiffStatus::Modified | DiffStatus::Deleted) => {
                (HashSet::new(), HashSet::new(), String::new())
            }
        };

        files.push(DiffFile {
            path,
            status,
            old_content,
            new_content,
            added_lines,
            removed_lines,
            patch_text,
        });
    }

    Ok(files)
}

fn git_show_file(repo_root: &Path, git_ref: &str, rel_path: &str) -> Option<String> {
    let spec = format!("{git_ref}:{rel_path}");
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["show", &spec])
        .output()
        .ok()?;
    if out.status.success() {
        String::from_utf8(out.stdout).ok()
    } else {
        None
    }
}

fn git_diff_hunks(
    repo_root: &Path,
    base_ref: &str,
    rel_path: &str,
) -> (HashSet<usize>, HashSet<usize>, String) {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["diff", "-U0", base_ref, "--", rel_path])
        .output();

    let Ok(out) = out else {
        return (HashSet::new(), HashSet::new(), String::new());
    };
    if !out.status.success() {
        return (HashSet::new(), HashSet::new(), String::new());
    }

    let patch_text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut added = HashSet::new();
    let mut removed = HashSet::new();

    for line in patch_text.lines() {
        if let Some(rest) = line.strip_prefix("@@ ") {
            if let Some(header) = rest.split(" @@").next() {
                let mut parts = header.split_whitespace();
                if let (Some(old_part), Some(new_part)) = (parts.next(), parts.next()) {
                    if let Some((start, count)) = parse_hunk_range(old_part.trim_start_matches('-'))
                    {
                        for l in start..start + count {
                            removed.insert(l);
                        }
                    }
                    if let Some((start, count)) = parse_hunk_range(new_part.trim_start_matches('+'))
                    {
                        for l in start..start + count {
                            added.insert(l);
                        }
                    }
                }
            }
        }
    }

    (added, removed, patch_text)
}

fn parse_hunk_range(s: &str) -> Option<(usize, usize)> {
    let mut parts = s.split(',');
    let start: usize = parts.next()?.parse().ok()?;
    let count: usize = match parts.next() {
        Some(c) => c.parse().ok()?,
        None => 1,
    };
    Some((start, count))
}

pub struct TempWorktree {
    repo_root: PathBuf,
    _tempdir: TempDir,
    worktree_path: PathBuf,
}

impl TempWorktree {
    pub fn create(repo_root: &Path, git_ref: &str) -> Result<Self> {
        let tempdir = tempfile::tempdir().context("Failed to create temp directory")?;
        let worktree_path = tempdir.path().join("wt");

        let out = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .args([
                "worktree",
                "add",
                "--detach",
                worktree_path.to_str().unwrap_or_default(),
                git_ref,
            ])
            .output()
            .context("Failed to run git worktree add")?;

        if !out.status.success() {
            bail!(
                "git worktree add failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }

        Ok(Self {
            repo_root: repo_root.to_path_buf(),
            _tempdir: tempdir,
            worktree_path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.worktree_path
    }
}

impl Drop for TempWorktree {
    fn drop(&mut self) {
        let _ = Command::new("git")
            .arg("-C")
            .arg(&self.repo_root)
            .args([
                "worktree",
                "remove",
                "--force",
                self.worktree_path.to_str().unwrap_or_default(),
            ])
            .output();
        let _ = Command::new("git")
            .arg("-C")
            .arg(&self.repo_root)
            .args(["worktree", "prune"])
            .output();
    }
}
