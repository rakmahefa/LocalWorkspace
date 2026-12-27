use crate::{EngineError, EntryKind, Result, WorkspaceEngine};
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
        let entries = self.list_files(path, 20_000)?;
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
            let mut ranges: Vec<(usize, usize)> = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                if !regex.is_match(line) { continue; }
                let start = i.saturating_sub(radius);
                let end = (i + radius + 1).min(lines.len());
                if let Some(last) = ranges.last_mut() {
                    if start <= last.1 { last.1 = last.1.max(end); continue; }
                }
                ranges.push((start, end));
            }
            for (start, end) in ranges {
                if result.excerpts.len() >= limit {
                    result.truncated = true;
                    return Ok(result);
                }
                let mut excerpt = String::new();
                let mut last = start;
                for line in &lines[start..end] {
                    if result.returned_bytes + line.len() as u64 > budget {
                        result.truncated = true;
                        break;
                    }
                    excerpt.push_str(line);
                    result.returned_bytes += line.len() as u64;
                    last += 1;
                }
                if last > start {
                    result.excerpts.push(ContextExcerpt {
                        path: entry.path.clone(), start_line: start + 1, end_line: last, text: excerpt,
                    });
                }
                if last < end { return Ok(result); }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(small.returned_bytes, 2);
    }
}
