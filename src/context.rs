use crate::{EngineError, EntryKind, FileEntry, ListResult, Result, WorkspaceEngine};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize)]
pub struct ContextExcerpt {
    pub path: PathBuf,
    pub start_line: usize,
    pub end_line: usize,
    pub text: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ContextResult {
    pub excerpts: Vec<ContextExcerpt>,
    pub returned_bytes: u64,
    pub effective_budget_bytes: u64,
    pub files_scanned: usize,
    pub skipped_non_utf8: usize,
    pub skipped_oversized: usize,
    pub truncated: bool,
}

impl WorkspaceEngine {
    /// Lexical context assembly. Each candidate is read once; no persistent index.
    pub fn smart_context(
        &self, query: &str, path: Option<&Path>, whole_word: bool,
        case_insensitive: bool, context_lines: usize, budget_bytes: u64,
        max_excerpts: usize,
    ) -> Result<ContextResult> {
        if query.is_empty() || query.len() > 1024 || query.contains('\n') {
            return Err(EngineError::InvalidPattern("query must be 1–1024 bytes on one line".into()));
        }
        let literal = regex::escape(query);
        let pattern = if whole_word { format!(r"\b{}\b", literal) } else { literal };
        let pattern = if case_insensitive { format!("(?i){pattern}") } else { pattern };
        let regex = Regex::new(&pattern).map_err(|e| EngineError::InvalidPattern(e.to_string()))?;
        let budget = budget_bytes.min(4 * 1024 * 1024);
        let limit = max_excerpts.min(256);
        let radius = context_lines.min(10);
        let mut result = ContextResult {
            excerpts: Vec::new(), returned_bytes: 0, effective_budget_bytes: budget,
            files_scanned: 0, skipped_non_utf8: 0, skipped_oversized: 0, truncated: false,
        };
        // list_files handles ignore rules and workspace confinement.
        let resolved = self.resolve(path)?;
        let entries = if resolved.is_file() {
            ListResult {
                entries: vec![FileEntry {
                    path: resolved.strip_prefix(self.root()).unwrap_or(&resolved).to_path_buf(),
                    kind: EntryKind::File,
                    size_bytes: Some(std::fs::metadata(&resolved)?.len()),
                }],
                truncated: false,
            }
        } else {
            self.list_files(path, 20_000)?
        };
        result.truncated = entries.truncated;
        for entry in entries.entries {
            if entry.kind != EntryKind::File { continue; }
            let size = entry.size_bytes.unwrap_or(0);
            // read_bytes is capped by max_read_bytes; never search a partial file.
            if size > self.max_read_bytes() {
                result.skipped_oversized += 1;
                continue;
            }
            let read = self.read_bytes(&entry.path, 0, None)?;
            result.files_scanned += 1;
            let Some(text) = read.text else { result.skipped_non_utf8 += 1; continue; };
            if read.truncated { result.truncated = true; continue; }
            let lines: Vec<&str> = text.split_inclusive('\n').collect();
            let mut ranges: Vec<(usize, usize, usize)> = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                if !regex.is_match(line) { continue; }
                let start = i.saturating_sub(radius);
                let end = (i + radius + 1).min(lines.len());
                if let Some(last) = ranges.last_mut() {
                    if start <= last.1 { last.1 = last.1.max(end); continue; }
                }
                ranges.push((start, end, i));
            }
            for (start, end, anchor) in ranges {
                if result.excerpts.len() >= limit {
                    result.truncated = true;
                    return Ok(result);
                }
                let remaining = budget - result.returned_bytes;
                let full_bytes: usize = lines[start..end].iter().map(|line| line.len()).sum();
                let (mut first, mut last) = (start, end);
                if full_bytes as u64 > remaining {
                    result.truncated = true;
                    // Keep the matching line before spending bytes on surrounding lines.
                    if lines[anchor].len() as u64 > remaining { continue; }
                    first = anchor;
                    last = anchor + 1;
                    let mut used = lines[anchor].len() as u64;
                    loop {
                        let mut expanded = false;
                        if first > start && used + lines[first - 1].len() as u64 <= remaining {
                            first -= 1;
                            used += lines[first].len() as u64;
                            expanded = true;
                        }
                        if last < end && used + lines[last].len() as u64 <= remaining {
                            used += lines[last].len() as u64;
                            last += 1;
                            expanded = true;
                        }
                        if !expanded { break; }
                    }
                }
                let text: String = lines[first..last].concat();
                result.returned_bytes += text.len() as u64;
                result.excerpts.push(ContextExcerpt {
                    path: entry.path.clone(), start_line: first + 1, end_line: last, text,
                });
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_scope_and_match_first_budget() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "long preceding line\nfoo\nend\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "foo\n").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.smart_context("foo", Some(Path::new("a.txt")), true, false, 1, 4, 10).unwrap();
        assert_eq!(got.excerpts.len(), 1);
        assert_eq!(got.excerpts[0].text, "foo\n");
        assert_eq!(got.excerpts[0].start_line, 2);
        assert!(got.truncated);
        assert_eq!(got.returned_bytes, 4);
    }

    #[test]
    fn merges_windows_and_respects_budget() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "a\nfoo\nfoo_bar\nfoo\nz\n").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.smart_context("foo", None, true, false, 1, 1024, 10).unwrap();
        assert_eq!(got.excerpts.len(), 1);
        assert_eq!(got.excerpts[0].start_line, 1);
        assert_eq!(got.excerpts[0].end_line, 5);
        let small = engine.smart_context("foo", None, true, false, 1, 2, 10).unwrap();
        assert!(small.truncated);
        assert_eq!(small.returned_bytes, 0);
    }
}
