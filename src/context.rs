use crate::{EngineError, EntryKind, FileEntry, ListResult, Result, WorkspaceEngine};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_CANDIDATE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CANDIDATES: usize = 512;
const MAX_CONTEXT_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CONTEXT_EXCERPTS: usize = 256;

#[derive(Debug, Serialize, Deserialize)]
pub struct ContextExcerpt {
    pub path: PathBuf,
    pub start_line: usize,
    pub end_line: usize,
    pub text: String,
    /// Deterministic lexical relevance score; higher-ranked excerpts are returned first.
    pub relevance_score: u32,
    /// Total literal matches represented by this excerpt.
    pub match_count: usize,
    /// Number of distinct matching lines represented by this excerpt.
    pub matched_lines: usize,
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

#[derive(Default)]
struct MatchRange {
    first: usize,
    end: usize,
    anchor: usize,
    matched_lines: usize,
    occurrences: usize,
    exact_case_occurrences: usize,
}

struct Candidate {
    score: u32,
    anchor_line: usize,
    excerpt: ContextExcerpt,
    anchor_text: String,
}

impl Candidate {
    fn retained_bytes(&self) -> usize {
        self.excerpt.text.len()
            .saturating_add(self.anchor_text.len())
            .saturating_add(self.excerpt.path.as_os_str().len())
    }
}

fn add_score(total: u32, amount: usize) -> u32 {
    total.saturating_add(amount.min(u32::MAX as usize) as u32)
}

fn file_relevance(path: &Path, query_folded: &str) -> u32 {
    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let filename_folded = filename.to_lowercase();
    let stem_folded = path.file_stem().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    let path_folded = path.to_string_lossy().to_lowercase();

    let name_score = if filename_folded == query_folded {
        3_000
    } else if stem_folded == query_folded {
        2_400
    } else if filename_folded.contains(query_folded) {
        1_200
    } else if path_folded.split(['/', '\\']).any(|part| part.contains(query_folded)) {
        300
    } else {
        0
    };

    let extension_bonus = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "rs" | "py" | "js" | "jsx" | "ts" | "tsx" | "go" | "java" | "c" | "h" | "cpp" | "cs" | "rb" | "php" | "swift" | "kt" | "scala" | "sh" => 30,
        _ => 0,
    };
    name_score + extension_bonus
}

fn excerpt_score(
    file_score: u32,
    range: &MatchRange,
    whole_word: bool,
    exact_case_bonus: usize,
) -> u32 {
    let span = range.end.saturating_sub(range.first).max(1);
    let density = range.matched_lines.saturating_mul(1_000) / span;
    let mut score = file_score;
    score = add_score(score, range.matched_lines.min(50) * 20);
    score = add_score(score, range.occurrences.min(100) * 8);
    score = add_score(score, density.min(1_000));
    score = add_score(score, exact_case_bonus.min(50) * 4);
    if whole_word {
        score = score.saturating_add(5);
    }
    score
}

impl WorkspaceEngine {
    /// Search literal text and rank nearby context windows globally.
    /// Scanning, candidate retention and returned output all have explicit bounds.
    pub fn smart_context(
        &self,
        query: &str,
        path: Option<&Path>,
        whole_word: bool,
        case_insensitive: bool,
        context_lines: usize,
        budget_bytes: u64,
        max_excerpts: usize,
    ) -> Result<ContextResult> {
        if query.is_empty() || query.len() > 1024 || query.contains('\n') || query.contains('\r') {
            return Err(EngineError::InvalidPattern(
                "query must be 1–1024 bytes on one line".into(),
            ));
        }

        let literal = regex::escape(query);
        let pattern = if whole_word {
            format!(r"\b{}\b", literal)
        } else {
            literal
        };
        let pattern = if case_insensitive {
            format!("(?i){pattern}")
        } else {
            pattern
        };
        let regex = Regex::new(&pattern)
            .map_err(|e| EngineError::InvalidPattern(e.to_string()))?;
        let budget = budget_bytes.min(MAX_CONTEXT_OUTPUT_BYTES);
        let limit = max_excerpts.min(MAX_CONTEXT_EXCERPTS);
        let radius = context_lines.min(10);
        let mut result = ContextResult {
            excerpts: Vec::new(),
            returned_bytes: 0,
            effective_budget_bytes: budget,
            files_scanned: 0,
            skipped_non_utf8: 0,
            skipped_oversized: 0,
            truncated: false,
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
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut candidate_bytes = 0usize;

        for entry in entries.entries {
            if entry.kind != EntryKind::File {
                continue;
            }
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
                Err(_) => {
                    result.skipped_non_utf8 += 1;
                    continue;
                }
            };
            let lines: Vec<&str> = text.split_inclusive('\n').collect();
            let mut ranges: Vec<MatchRange> = Vec::new();

            for (line_index, line) in lines.iter().enumerate() {
                let mut occurrences = 0usize;
                let mut exact_case_occurrences = 0usize;
                for found in regex.find_iter(line) {
                    occurrences = occurrences.saturating_add(1);
                    if found.as_str() == query {
                        exact_case_occurrences = exact_case_occurrences.saturating_add(1);
                    }
                }
                if occurrences == 0 {
                    continue;
                }

                let first = line_index.saturating_sub(radius);
                let end = (line_index + radius + 1).min(lines.len());
                if let Some(last) = ranges.last_mut() {
                    if first <= last.end {
                        last.end = last.end.max(end);
                        last.matched_lines = last.matched_lines.saturating_add(1);
                        last.occurrences = last.occurrences.saturating_add(occurrences);
                        last.exact_case_occurrences = last.exact_case_occurrences
                            .saturating_add(exact_case_occurrences);
                        continue;
                    }
                }
                ranges.push(MatchRange {
                    first,
                    end,
                    anchor: line_index,
                    matched_lines: 1,
                    occurrences,
                    exact_case_occurrences,
                });
            }

            let file_score = file_relevance(&entry.path, &query_folded);
            for range in ranges {
                let excerpt_text = lines[range.first..range.end].concat();
                let anchor_text = lines[range.anchor].to_owned();
                let excerpt = ContextExcerpt {
                    path: entry.path.clone(),
                    start_line: range.first + 1,
                    end_line: range.end,
                    text: excerpt_text,
                    relevance_score: excerpt_score(
                        file_score,
                        &range,
                        whole_word,
                        range.exact_case_occurrences,
                    ),
                    match_count: range.occurrences,
                    matched_lines: range.matched_lines,
                };
                let candidate = Candidate {
                    score: excerpt.relevance_score,
                    anchor_line: range.anchor + 1,
                    excerpt,
                    anchor_text,
                };
                let needed = candidate.retained_bytes();
                if needed > MAX_CANDIDATE_BYTES {
                    result.truncated = true;
                    continue;
                }

                // Keep a bounded top-candidate pool. Stable traversal plus
                // path/line tie-breaking makes the final ordering reproducible.
                while candidates.len() >= MAX_CANDIDATES
                    || candidate_bytes.saturating_add(needed) > MAX_CANDIDATE_BYTES
                {
                    let Some((worst_index, worst_score)) = candidates.iter().enumerate()
                        .min_by_key(|(_, item)| item.score)
                        .map(|(index, item)| (index, item.score))
                    else {
                        break;
                    };
                    if candidate.score <= worst_score {
                        result.truncated = true;
                        break;
                    }
                    let removed = candidates.swap_remove(worst_index);
                    candidate_bytes = candidate_bytes.saturating_sub(removed.retained_bytes());
                    result.truncated = true;
                }

                if candidates.len() >= MAX_CANDIDATES
                    || candidate_bytes.saturating_add(needed) > MAX_CANDIDATE_BYTES
                {
                    result.truncated = true;
                    continue;
                }
                candidate_bytes += needed;
                candidates.push(candidate);
            }
        }

        candidates.sort_by(|a, b| {
            b.score.cmp(&a.score)
                .then_with(|| a.excerpt.path.cmp(&b.excerpt.path))
                .then_with(|| a.excerpt.start_line.cmp(&b.excerpt.start_line))
        });
        if candidates.len() > limit {
            candidates.truncate(limit);
            result.truncated = true;
        }

        for candidate in candidates {
            let remaining = budget.saturating_sub(result.returned_bytes);
            let mut excerpt = candidate.excerpt;
            if excerpt.text.len() as u64 > remaining {
                result.truncated = true;
                if candidate.anchor_text.len() as u64 > remaining {
                    continue;
                }
                excerpt.text = candidate.anchor_text;
                excerpt.start_line = candidate.anchor_line;
                excerpt.end_line = candidate.anchor_line;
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

    #[test]
    fn exact_case_and_dense_matches_improve_ranking() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "needle\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "Needle\nNeedle\n").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.smart_context("Needle", None, false, true, 0, 1024, 10).unwrap();
        assert_eq!(got.excerpts[0].path, PathBuf::from("b.txt"));
        assert_eq!(got.excerpts[0].match_count, 2);
        assert_eq!(got.excerpts[0].matched_lines, 2);
    }

    #[test]
    fn exact_filename_is_a_strong_relevance_signal() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("other.txt"), "needle\nneedle\nneedle\n").unwrap();
        std::fs::write(dir.path().join("needle.txt"), "needle\n").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.smart_context("needle", None, false, false, 0, 1024, 10).unwrap();
        assert_eq!(got.excerpts[0].path, PathBuf::from("needle.txt"));
    }

    #[test]
    fn rejects_empty_and_multiline_queries() {
        let dir = tempfile::tempdir().unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        assert!(engine.smart_context("", None, false, false, 0, 1024, 10).is_err());
        assert!(engine.smart_context("a\nb", None, false, false, 0, 1024, 10).is_err());
    }

}
