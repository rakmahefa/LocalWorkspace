use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ListResult {
    pub entries: Vec<FileEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub kind: EntryKind,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind { File, Directory, Symlink }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadResult {
    pub path: PathBuf,
    pub offset_bytes: u64,
    pub total_bytes: u64,
    pub returned_bytes: usize,
    pub truncated: bool,
    pub bytes_base64: String,
    pub text: Option<String>,
    pub utf8_error_offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchMatch {
    pub path: PathBuf,
    pub line_number: u64,
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchResult {
    pub matches: Vec<SearchMatch>,
    pub files_scanned: u64,
    pub non_utf8_files: u64,
    pub oversized_files: u64,
    pub matches_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LineRecord {
    pub line_number: u64,
    pub byte_offset: u64,
    pub bytes_base64: String,
    pub text: Option<String>,
    pub utf8_error_offset: Option<usize>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LineReadResult {
    pub path: PathBuf,
    pub total_bytes: u64,
    pub total_lines: u64,
    pub lines: Vec<LineRecord>,
    pub next_line: Option<u64>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadBatchItem {
    pub requested_path: PathBuf,
    pub result: Option<ReadResult>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadBatchResult {
    pub items: Vec<ReadBatchItem>,
    pub total_returned_bytes: u64,
    pub budget_bytes: u64,
    pub effective_budget_bytes: u64,
    pub budget_limited: bool,
    pub budget_exhausted: bool,
    pub remaining_paths: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkspaceMetadata {
    pub path: PathBuf,
    pub kind: EntryKind,
    pub size_bytes: Option<u64>,
    pub modified_unix_seconds: Option<u64>,
    pub readonly: bool,
}
