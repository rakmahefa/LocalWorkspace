use base64::Engine as _;
use crate::{EngineError, FileEntry, EntryKind, ListResult, ReadResult, Result, SearchMatch, SearchResult, WorkspacePolicy, WorkspaceRoot, WorkspacePath};
use ignore::WalkBuilder;
use regex::Regex;
const MAX_SINGLE_READ_BYTES: u64 = 4 * 1024 * 1024;
const MAX_LIST_ENTRIES: usize = 20_000;
const MAX_SEARCH_MATCHES: usize = 5_000;
const MAX_BATCH_PATHS: usize = 64;
const MAX_BATCH_BYTES: u64 = 4 * 1024 * 1024;

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// Bounded, workspace-confined file access. No text decoding is implicit.
pub struct WorkspaceEngine {
    root: PathBuf,
    max_read_bytes: u64,
    max_search_file_bytes: u64,
    policy: WorkspacePolicy,
}

impl WorkspaceEngine {
    pub fn new(root: impl AsRef<Path>, max_read_bytes: u64) -> Result<Self> {
        Self::with_policy(root, max_read_bytes, WorkspacePolicy::read_only())
    }

    pub fn with_policy(
        root: impl AsRef<Path>,
        max_read_bytes: u64,
        policy: WorkspacePolicy,
    ) -> Result<Self> {
        let workspace = WorkspaceRoot::new(root)?;
        Ok(Self {
            root: workspace.path().to_path_buf(),
            max_read_bytes: max_read_bytes.clamp(1, MAX_SINGLE_READ_BYTES),
            max_search_file_bytes: 4 * 1024 * 1024,
            policy,
        })
    }

    pub fn root(&self) -> &Path { &self.root }

    pub fn policy(&self) -> &WorkspacePolicy { &self.policy }

    pub fn resolve_destination(&self, path: &Path) -> Result<WorkspacePath> {
        self.policy.require(crate::Capability::Write)?;
        WorkspaceRoot::from_canonical(self.root.clone()).resolve_destination(path)
    }

    pub fn max_read_bytes(&self) -> u64 { self.max_read_bytes }

    pub fn max_search_file_bytes(&self) -> u64 { self.max_search_file_bytes }

    pub(crate) fn resolve(&self, path: Option<&Path>) -> Result<PathBuf> {
        self.policy.require(crate::Capability::Read)?;
        let workspace = WorkspaceRoot::from_canonical(self.root.clone());
        workspace.resolve_existing(path.unwrap_or(Path::new(".")))
    }

    pub fn inspect_path(&self, path: &Path) -> Result<crate::WorkspaceMetadata> {
        let resolved = self.resolve(Some(path))?;
        let metadata = std::fs::metadata(&resolved)?;
        let modified_unix_seconds = metadata.modified().ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs());
        Ok(crate::WorkspaceMetadata {
            path: resolved.strip_prefix(&self.root).unwrap_or(&resolved).to_path_buf(),
            kind: if metadata.is_dir() { EntryKind::Directory } else { EntryKind::File },
            size_bytes: if metadata.is_file() { Some(metadata.len()) } else { None },
            modified_unix_seconds,
            readonly: metadata.permissions().readonly(),
        })
    }

    pub fn list_files(&self, path: Option<&Path>, max_entries: usize) -> Result<ListResult> {
        let start = self.resolve(path)?;
        if !start.is_dir() { return Err(EngineError::NotADirectory(start)); }
        let max_entries = max_entries.min(MAX_LIST_ENTRIES);
        let mut entries = Vec::new();
        let mut truncated = false;
        let walker = WalkBuilder::new(&start)
            .hidden(false)
            .git_ignore(true)
            .git_exclude(true)
            .parents(true)
            .follow_links(false)
            .build();
        for item in walker {
            let item = item.map_err(|e| std::io::Error::other(e.to_string()))?;
            let p = item.path();
            if p == start { continue; }
            if entries.len() >= max_entries { truncated = true; break; }
            let meta = std::fs::symlink_metadata(p)?;
            let kind = if meta.file_type().is_symlink() { EntryKind::Symlink }
                else if meta.is_dir() { EntryKind::Directory } else { EntryKind::File };
            let relative = p.strip_prefix(&self.root).unwrap_or(p).to_path_buf();
            entries.push(FileEntry {
                path: relative,
                kind,
                size_bytes: if meta.is_file() { Some(meta.len()) } else { None },
            });
        }
        entries.sort_by(|a,b| a.path.cmp(&b.path));
        Ok(ListResult { entries, truncated })
    }

    /// Read an exact byte window. Invalid UTF-8 never changes or discards the bytes.
    pub fn read_bytes(&self, path: &Path, offset_bytes: u64, limit_bytes: Option<u64>) -> Result<ReadResult> {
        let file_path = self.resolve(Some(path))?;
        if !file_path.is_file() { return Err(EngineError::NotAFile(file_path)); }
        let mut file = File::open(&file_path)?;
        let total_bytes = file.metadata()?.len();
        if offset_bytes > total_bytes {
            return Err(EngineError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput, "offset exceeds file length"
            )));
        }
        let requested = limit_bytes.unwrap_or(self.max_read_bytes).min(self.max_read_bytes);
        let count = requested.min(total_bytes - offset_bytes);
        file.seek(SeekFrom::Start(offset_bytes))?;
        let mut bytes = Vec::with_capacity(count as usize);
        file.take(count).read_to_end(&mut bytes)?;
        let (text, utf8_error_offset) = match std::str::from_utf8(&bytes) {
            Ok(s) => (Some(s.to_owned()), None),
            Err(e) => (None, Some(e.valid_up_to())),
        };
        Ok(ReadResult {
            path: file_path.strip_prefix(&self.root).unwrap_or(&file_path).to_path_buf(),
            offset_bytes, total_bytes, returned_bytes: bytes.len(),
            truncated: offset_bytes + (bytes.len() as u64) < total_bytes,
            bytes_base64: base64::engine::general_purpose::STANDARD.encode(&bytes), text, utf8_error_offset,
        })
    }


    /// Read a bounded line window while preserving the exact bytes of each line.
    pub fn read_lines(
        &self,
        path: &Path,
        start_line: u64,
        max_lines: usize,
        max_bytes: Option<u64>,
    ) -> Result<crate::LineReadResult> {
        let file_path = self.resolve(Some(path))?;
        if !file_path.is_file() {
            return Err(EngineError::NotAFile(file_path));
        }
        // Scan in chunks: even a single very long line cannot grow memory
        // beyond the output budget. Count all lines for the existing API.
        const MAX_LINE_SCAN_BYTES: u64 = 64 * 1024 * 1024;
        use std::io::BufRead as _;
        let file = File::open(&file_path)?;
        let size = file.metadata()?.len();
        if size > MAX_LINE_SCAN_BYTES {
            return Err(EngineError::TooLarge { size, limit: MAX_LINE_SCAN_BYTES });
        }
        let mut reader = std::io::BufReader::new(file.take(MAX_LINE_SCAN_BYTES + 1));
        let start_line = start_line.max(1);
        let byte_budget = max_bytes.unwrap_or(self.max_read_bytes).min(self.max_read_bytes);
        let mut used = 0u64;
        let mut total_bytes = 0u64;
        let mut total_lines = 0u64;
        let mut line_offset = 0u64;
        let mut line_len = 0u64;
        let mut selected = Vec::new();
        let mut lines = Vec::new();
        let mut next_line = None;
        let mut truncated = false;

        loop {
            let buf = reader.fill_buf()?;
            let eof = buf.is_empty();
            if eof && line_len == 0 { break; }
            let count = if eof { 0 } else {
                buf.iter().position(|&b| b == b'\n').map_or(buf.len(), |i| i + 1)
            };
            let ended = eof || (count > 0 && buf[count - 1] == b'\n');
            let number = total_lines + 1;
            let eligible = number >= start_line && next_line.is_none()
                && lines.len() < max_lines && used < byte_budget;
            if eligible {
                let take = count.min((byte_budget - used) as usize);
                selected.extend_from_slice(&buf[..take]);
                used += take as u64;
            }
            line_len += count as u64;
            total_bytes += count as u64;
            if total_bytes > MAX_LINE_SCAN_BYTES {
                return Err(EngineError::TooLarge { size: total_bytes, limit: MAX_LINE_SCAN_BYTES });
            }
            reader.consume(count);
            if !ended { continue; }
            total_lines += 1;
            if number >= start_line && next_line.is_none() {
                if selected.is_empty() {
                    next_line = Some(number);
                    truncated = true;
                } else {
                    let partial = (selected.len() as u64) < line_len;
                    let (text, utf8_error_offset) = match std::str::from_utf8(&selected) {
                        Ok(value) => (Some(value.to_owned()), None),
                        Err(error) => (None, Some(error.valid_up_to())),
                    };
                    lines.push(crate::LineRecord {
                        line_number: number,
                        byte_offset: line_offset,
                        bytes_base64: base64::engine::general_purpose::STANDARD.encode(&selected),
                        text, utf8_error_offset, truncated: partial,
                    });
                    if partial {
                        next_line = Some(number);
                        truncated = true;
                    }
                }
            }
            selected.clear();
            line_offset = total_bytes;
            line_len = 0;
            if eof { break; }
        }

        let relative = file_path.strip_prefix(&self.root).unwrap_or(&file_path).to_path_buf();
        Ok(crate::LineReadResult {
            path: relative,
            total_bytes,
            total_lines,
            lines,
            next_line,
            truncated,
        })
    }

    /// Read several files under one shared byte budget; individual failures remain visible.
    pub fn read_multiple(
        &self,
        paths: &[PathBuf],
        budget_bytes: u64,
    ) -> crate::ReadBatchResult {
        let mut items = Vec::new();
        let effective_budget_bytes = budget_bytes.min(MAX_BATCH_BYTES);
        let budget_limited = budget_bytes > effective_budget_bytes;
        let mut remaining = effective_budget_bytes;
        let mut total_returned_bytes = 0u64;
        let mut remaining_paths = 0usize;
        let path_limit = paths.len().min(MAX_BATCH_PATHS);

        for (index, path) in paths.iter().take(path_limit).enumerate() {
            if remaining == 0 {
                remaining_paths = paths.len() - index;
                break;
            }
            match self.read_bytes(path, 0, Some(remaining)) {
                Ok(result) => {
                    let returned = result.returned_bytes as u64;
                    remaining = remaining.saturating_sub(returned);
                    total_returned_bytes += returned;
                    items.push(crate::ReadBatchItem {
                        requested_path: path.clone(),
                        result: Some(result),
                        error: None,
                    });
                }
                Err(error) => items.push(crate::ReadBatchItem {
                    requested_path: path.clone(),
                    result: None,
                    error: Some(error.to_string()),
                }),
            }
        }

        if remaining_paths == 0 { remaining_paths = paths.len() - path_limit; }
        let last_item_truncated = items.last().and_then(|item| item.result.as_ref()).is_some_and(|read| read.truncated);
        crate::ReadBatchResult {
            items,
            total_returned_bytes,
            budget_bytes,
            effective_budget_bytes,
            budget_limited,
            budget_exhausted: remaining == 0 && (remaining_paths > 0 || last_item_truncated),
            remaining_paths,
        }
    }

    pub fn search_text(
        &self, pattern: &str, path: Option<&Path>, case_insensitive: bool, max_matches: usize,
    ) -> Result<SearchResult> {
        let max_matches = max_matches.min(MAX_SEARCH_MATCHES);
        let regex = Regex::new(&if case_insensitive { format!("(?i){pattern}") } else { pattern.to_owned() })
            .map_err(|e| EngineError::InvalidPattern(e.to_string()))?;
        let start = self.resolve(path)?;
        let walker = WalkBuilder::new(&start)
            .hidden(false).git_ignore(true).git_exclude(true)
            .parents(true).follow_links(false).build();
        let mut result = SearchResult { matches: Vec::new(), files_scanned: 0, non_utf8_files: 0, oversized_files: 0, matches_truncated: false };
        for item in walker {
            let item = item.map_err(|e| std::io::Error::other(e.to_string()))?;
            let p = item.path();
            let metadata = std::fs::symlink_metadata(p)?;
            if metadata.file_type().is_symlink() || !metadata.is_file() { continue; }
            if metadata.len() > self.max_search_file_bytes { result.oversized_files += 1; continue; }
            let bytes = std::fs::read(p)?;
            result.files_scanned += 1;
            let content = match std::str::from_utf8(&bytes) {
                Ok(s) => s,
                Err(_) => { result.non_utf8_files += 1; continue; }
            };
            for (index, line) in content.lines().enumerate() {
                if regex.is_match(line) {
                    if result.matches.len() >= max_matches {
                        result.matches_truncated = true;
                        return Ok(result);
                    }
                    result.matches.push(SearchMatch {
                        path: p.strip_prefix(&self.root).unwrap_or(p).to_path_buf(),
                        line_number: index as u64 + 1,
                        line: line.to_owned(),
                    });
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn byte_reads_preserve_invalid_utf8_and_report_it() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("raw.bin"), [0x61, 0xff, 0x62]).unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.read_bytes(Path::new("raw.bin"), 0, None).unwrap();
        assert_eq!(got.bytes_base64, "Yf9i");
        assert_eq!(got.text, None);
        assert_eq!(got.utf8_error_offset, Some(1));
        assert!(!got.truncated);
    }

    #[test]
    fn byte_reads_are_bounded_and_mark_truncation() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("large.txt"), b"abcdef").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 3).unwrap();
        let got = engine.read_bytes(Path::new("large.txt"), 2, None).unwrap();
        assert_eq!(got.bytes_base64, "Y2Rl");
        assert!(got.truncated);
        assert_eq!(got.total_bytes, 6);
    }

    #[test]
    fn refuses_paths_outside_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        assert!(matches!(engine.read_bytes(outside.path(), 0, None), Err(EngineError::OutsideWorkspace(_))));
    }

    #[test]
    fn search_returns_structured_matches() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "alpha\nbeta alpha\n").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.search_text("alpha", None, false, 10).unwrap();
        assert_eq!(got.matches.len(), 2);
        assert_eq!(got.matches[1].line_number, 2);
    }

    #[test]
    fn line_reads_preserve_bytes_and_report_utf8_errors() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("lines.bin"), [b'a', b'\n', 0xff, b'\n', b'z']).unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let got = engine.read_lines(Path::new("lines.bin"), 2, 2, None).unwrap();
        assert_eq!(got.total_lines, 3);
        assert_eq!(got.lines.len(), 2);
        assert_eq!(got.lines[0].bytes_base64, "/wo=");
        assert_eq!(got.lines[0].utf8_error_offset, Some(0));
        assert_eq!(got.lines[1].text.as_deref(), Some("z"));
    }

    #[test]
    fn line_reads_stream_large_lines_and_count_to_eof() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("large.txt"), format!("{}\nlast", "x".repeat(5 * 1024 * 1024))).unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 8).unwrap();
        let got = engine.read_lines(Path::new("large.txt"), 1, 2, None).unwrap();
        assert_eq!(got.total_lines, 2);
        assert_eq!(got.total_bytes, 5 * 1024 * 1024 + 5);
        assert_eq!(got.lines[0].text.as_deref(), Some("xxxxxxxx"));
        assert!(got.lines[0].truncated);
        assert_eq!(got.next_line, Some(1));
        let last = engine.read_lines(Path::new("large.txt"), 2, 1, None).unwrap();
        assert_eq!(last.lines[0].text.as_deref(), Some("last"));
        assert_eq!(last.lines[0].byte_offset, 5 * 1024 * 1024 + 1);
        assert!(!last.truncated);
    }

    #[test]
    fn multi_file_reads_obey_a_shared_budget() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), b"abcd").unwrap();
        fs::write(dir.path().join("b.txt"), b"efgh").unwrap();
        let engine = WorkspaceEngine::new(dir.path(), 1024).unwrap();
        let paths = vec![PathBuf::from("a.txt"), PathBuf::from("b.txt")];
        let got = engine.read_multiple(&paths, 6);
        assert_eq!(got.total_returned_bytes, 6);
        assert!(got.budget_exhausted);
        assert_eq!(got.remaining_paths, 0);
        assert_eq!(got.items.len(), 2);
        assert_eq!(got.items[1].result.as_ref().unwrap().bytes_base64, "ZWY=");
    }

}
