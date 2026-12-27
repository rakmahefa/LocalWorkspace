use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ListResult {\n    pub entries: Vec<FileEntry>,\n    pub truncated: bool,\n}\n\n#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]\npub struct FileEntry {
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
    pub bytes: Vec<u8>,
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
    pub non_utf8_files: u64,\n    pub oversized_files: u64,
    pub matches_truncated: bool,
}
