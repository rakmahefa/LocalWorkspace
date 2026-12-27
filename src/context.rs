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
    /// Deterministic lexical relevance score; higher-ranked excerpts are returned first.
    pub relevance_score: u32,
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
    /// Rank lexical context candidates globally without a persistent index.
    /// Candidate memory and final output are independently bounded to 4 MiB.
    pub fn smart_context(
        &self, query: &str, path: Option<&Path>, whole_word: bool,
        case_insensitive: bool, context_lines: usize, budget_bytes: u64,
        max_excerpts: usize,
    ) -> Result<ContextResult> {
        if query.is_empty() || query.len() > 1024 || query.contains('\n') {
            return Err(EngineError::InvalidPattern("query must be 1–1024 bytes on one line".into()));
        }
        const MAX_CANDIDATE_BYTES: usize = 4 * 1024 * 1024;
        const MAX_CANDIDATES: usize = 512;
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
        let query_folded = query.to_lowercase();
        let mut candidates: Vec<(u32, usize, ContextExcerpt, String)> = Vec::new();
        let mut candidate_bytes = 0usize;

        for entry in entries.entries {
            if entry.kind != EntryKind::File { continue; }
            if entry.size_bytes.unwrap_or(0) > self.max_search_file_bytes() {
                result.skipped_oversized += 1;
                continue;
            }
            use std::io::Read as _;
            let file = std::fs::File::open(self.resolve(Some(&entry.path))?)?;
            let mut bytes = Vec::new();
            file.take(self.max_search_file_bytes() + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > self.max_search_file_bytes() {
                result.skipped_oversized += 1;
                continue;
            }
            result.files_scanned += 1;
            let text = match std::str::from_utf8(&bytes) {
                Ok(text) => text,
                Err(_) => { result.skipped_non_utf8 += 1; continue; }
            };
            let lines: Vec<&str> = text.split_inclusive('\n').collect();
            let mut ranges: Vec<(usize, usize, usize, usize)> = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                if !regex.is_match(line) { continue; }
                if let Some(last) = ranges.last_mut() {
                    let start = i.saturating_sub(radius);
                    if start <= last.1 {
                        last.1 = (i + radius + 1).min(lines.len());
                        last.3 += 1;
                        continue;
                    }
                }
                ranges.push((i.saturating_sub(radius), (i + radius + 1).min(lines.len()), i, 1));
            }
            let filename = entry.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let filename_match = if filename.to_lowercase().contains(&query_folded) { 1000 } else { 0 };
            let extension_bonus = match entry.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
                "rs" | "py" | "js" | "jsx" | "ts" | "tsx" | "go" | "java" | "c" | "h" | "cpp" | "cs" | "rb" | "php" | "swift" | "kt" => 25,
                _ => 0,
            };
            for (first, last, anchor, match_count) in ranges {
                let excerpt_text = lines[first..last].concat();
                let anchor_text = lines[anchor].to_owned();
                let bytes_needed = excerpt_text.len().saturating_add(anchor_text.len());
                if bytes_needed > MAX_CANDIDATE_BYTES {
                    result.truncated = true;
                    continue;
                }
                let score = filename_match
                    + extension_bonus
                    + (match_count.min(100) as u32 * 10)
                    + if whole_word { 5 } else { 0 };
                // Keep a bounded, deterministic top-candidate pool. Evict the
                // weakest candidate when a stronger one needs room.
                while candidates.len() >= MAX_CANDIDATES
                    || candidate_bytes.saturating_add(bytes_needed) > MAX_CANDIDATE_BYTES
                {
                    let Some((worst_index, worst_score)) = candidates.iter().enumerate()
                        .min_by_key(|(_, item)| item.0)
                        .map(|(i, item)| (i, item.0)) else { break; };
                    if score <= worst_score {
                        result.truncated = true;
                        break;
                    }
                    let removed = candidates.swap_remove(worst_index);
                    candidate_bytes = candidate_bytes.saturating_sub(
                        removed.2.text.len().saturating_add(removed.3.len())
                    );
                    result.truncated = true;
                }
                if candidates.len() >= MAX_CANDIDATES
                    || candidate_bytes.saturating_add(bytes_needed) > MAX_CANDIDATE_BYTES
                {
                    result.truncated = true;
                    continue;
                }
                candidate_bytes += bytes_needed;
                candidates.push((score, anchor + 1, ContextExcerpt {
                    path: entry.path.clone(), start_line: first + 1, end_line: last,
                    text: excerpt_text, relevance_score: score,
                }, anchor_text));
            }
        }

        candidates.sort_by(|a, b| b.0.cmp(&a.0)
            .then_with(|| a.2.path.cmp(&b.2.path))
            .then_with(|| a.2.start_line.cmp(&b.2.start_line)));
        if candidates.len() > limit {
            candidates.truncate(limit);
            result.truncated = true;
        }
        for (_, anchor_line, mut excerpt, anchor_text) in candidates {
            let remaining = budget.saturating_sub(result.returned_bytes);
            if excerpt.text.len() as u64 > remaining {
                result.truncated = true;
                if anchor_text.len() as u64 > remaining { continue; }
                excerpt.text = anchor_text;
                excerpt.start_line = anchor_line;
                excerpt.end_line = anchor_line;
            }
            result.returned_bytes += excerpt.text.len() as u64;
            result.excerpts.push(excerpt);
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
    fn searches_beyond_single_read_limit() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("large.txt"), "padding\n".repeat(100) + "needle\n").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 16).unwrap();
        let got = engine.smart_context("needle", None, true, false, 0, 100, 10).unwrap();
        assert_eq!(got.excerpts[0].start_line, 101);
        assert_eq!(got.excerpts[0].text, "needle\n");
        assert_eq!(got.skipped_oversized, 0);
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
    #[test]
    fn ranks_filename_and_match_density_before_path_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a_misc.rs"), "needle\n").unwrap();
        std::fs::write(dir.path().join("needle.rs"), "needle\nneedle\nneedle\n").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.smart_context("needle", None, true, false, 0, 1024, 10).unwrap();
        assert_eq!(got.excerpts[0].path, PathBuf::from("needle.rs"));
        assert!(got.excerpts[0].relevance_score > got.excerpts[1].relevance_score);
    }

    #[test]
    fn candidate_pool_and_output_budget_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..600 {
            std::fs::write(dir.path().join(format!("f{i:03}.txt")), "needle\n").unwrap();
        }
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.smart_context("needle", None, true, false, 0, 1024, 600).unwrap();
        assert!(got.excerpts.len() <= 256);
        assert!(got.returned_bytes <= 1024);
        assert!(got.truncated);
    }

}
