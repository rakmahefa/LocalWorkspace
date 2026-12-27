use crate::{EngineError, FileEntry, EntryKind, ListResult, ReadResult, Result, SearchMatch, SearchResult};
use ignore::WalkBuilder;
use regex::Regex;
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
}

impl WorkspaceEngine {
    pub fn new(root: impl AsRef<Path>, max_read_bytes: u64) -> Result<Self> {
        let root = root.as_ref().canonicalize()?;
        if !root.is_dir() {
            return Err(EngineError::NotADirectory(root));
        }
        Ok(Self {
            root,
            max_read_bytes: max_read_bytes.max(1),
            max_search_file_bytes: 4 * 1024 * 1024,
        })
    }

    pub fn root(&self) -> &Path { &self.root }

    fn resolve(&self, path: Option<&Path>) -> Result<PathBuf> {
        let candidate = match path {
            Some(p) if p.is_absolute() => p.to_path_buf(),
            Some(p) => self.root.join(p),
            None => self.root.clone(),
        };
        let resolved = candidate.canonicalize().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                EngineError::NotFound(candidate.clone())
            } else { EngineError::Io(e) }
        })?;
        if !resolved.starts_with(&self.root) {
            return Err(EngineError::OutsideWorkspace(resolved));
        }
        Ok(resolved)
    }

    pub fn list_files(&self, path: Option<&Path>, max_entries: usize) -> Result<ListResult> {
        let start = self.resolve(path)?;
        if !start.is_dir() { return Err(EngineError::NotADirectory(start)); }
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
            bytes, text, utf8_error_offset,
        })
    }

    pub fn search_text(
        &self, pattern: &str, path: Option<&Path>, case_insensitive: bool, max_matches: usize,
    ) -> Result<SearchResult> {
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
        assert_eq!(got.bytes, vec![0x61, 0xff, 0x62]);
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
        assert_eq!(got.bytes, b"cde");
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
}
