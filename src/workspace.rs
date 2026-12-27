use crate::{EngineError, Result};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability { Read, Write, Delete, Execute, Git, RemoteGit }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspacePolicy {
    pub read: bool,
    pub write: bool,
    pub delete: bool,
    pub execute: bool,
    pub git: bool,
    pub remote_git: bool,
}

impl WorkspacePolicy {
    pub fn read_only() -> Self {
        Self { read: true, write: false, delete: false, execute: false, git: false, remote_git: false }
    }

    pub fn require(&self, capability: Capability) -> Result<()> {
        let (allowed, name) = match capability {
            Capability::Read => (self.read, "read"),
            Capability::Write => (self.write, "write"),
            Capability::Delete => (self.delete, "delete"),
            Capability::Execute => (self.execute, "execute"),
            Capability::Git => (self.git, "git"),
            Capability::RemoteGit => (self.remote_git && self.git, "remote_git"),
        };
        if allowed { Ok(()) } else { Err(EngineError::PermissionDenied(name)) }
    }
}

#[derive(Debug, Clone)]
pub struct WorkspaceRoot { root: PathBuf }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspacePath {
    absolute: PathBuf,
    relative: PathBuf,
    exists: bool,
}

impl WorkspacePath {
    pub fn absolute(&self) -> &Path { &self.absolute }
    pub fn relative(&self) -> &Path { &self.relative }
    pub fn exists(&self) -> bool { self.exists }
}

impl WorkspaceRoot {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().canonicalize()?;
        if !root.is_dir() { return Err(EngineError::NotADirectory(root)); }
        Ok(Self { root })
    }

    pub(crate) fn from_canonical(root: PathBuf) -> Self { Self { root } }
    pub fn path(&self) -> &Path { &self.root }

    fn relative_path(&self, path: &Path) -> Result<PathBuf> {
        let relative = if path.is_absolute() {
            path.strip_prefix(&self.root)
                .map_err(|_| EngineError::OutsideWorkspace(path.to_path_buf()))?
        } else { path };
        let mut clean = PathBuf::new();
        for component in relative.components() {
            match component {
                Component::Normal(part) => clean.push(part),
                Component::CurDir => {},
                Component::ParentDir => return Err(EngineError::InvalidWorkspacePath(path.display().to_string())),
                Component::RootDir | Component::Prefix(_) => return Err(EngineError::InvalidWorkspacePath(path.display().to_string())),
            }
        }
        Ok(clean)
    }

    pub fn resolve_existing(&self, path: &Path) -> Result<PathBuf> {
        let relative = self.relative_path(path)?;
        let candidate = self.root.join(relative);
        let resolved = candidate.canonicalize().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound { EngineError::NotFound(candidate.clone()) }
            else { EngineError::Io(error) }
        })?;
        if !resolved.starts_with(&self.root) { return Err(EngineError::OutsideWorkspace(resolved)); }
        Ok(resolved)
    }

    /// Resolve a destination whose leaf may not exist. The nearest existing ancestor is
    /// canonicalized and checked before missing normal components are appended.
    /// Callers must still use handle-relative/no-follow primitives for race-free mutation.
    pub fn resolve_destination(&self, path: &Path) -> Result<WorkspacePath> {
        let relative = self.relative_path(path)?;
        if relative.as_os_str().is_empty() {
            return Err(EngineError::InvalidWorkspacePath(path.display().to_string()));
        }
        let mut ancestor = self.root.clone();
        let mut missing = Vec::new();
        for component in relative.components() {
            let Component::Normal(part) = component else { continue };
            if !missing.is_empty() {
                missing.push(part.to_os_string());
                continue;
            }
            let candidate = ancestor.join(part);
            match std::fs::symlink_metadata(&candidate) {
                Ok(_) => {
                    let canonical = candidate.canonicalize()?;
                    if !canonical.starts_with(&self.root) {
                        return Err(EngineError::OutsideWorkspace(canonical));
                    }
                    ancestor = canonical;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing.push(part.to_os_string()),
                Err(error) => return Err(EngineError::Io(error)),
            }
            if !missing.is_empty() {
                // Remaining components are appended lexically after the first missing parent.
                continue;
            }
        }
        let mut absolute = ancestor;
        for part in missing { absolute.push(part); }
        if !absolute.starts_with(&self.root) { return Err(EngineError::OutsideWorkspace(absolute)); }
        Ok(WorkspacePath { absolute, relative, exists: path_exists_no_follow(&self.root.join(relative_path_ref(path, &self.root)?)) })
    }
}

fn relative_path_ref<'a>(path: &'a Path, root: &'a Path) -> Result<&'a Path> {
    if path.is_absolute() {
        path.strip_prefix(root).map_err(|_| EngineError::OutsideWorkspace(path.to_path_buf()))
    } else { Ok(path) }
}

fn path_exists_no_follow(path: &Path) -> bool { std::fs::symlink_metadata(path).is_ok() }

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn destination_resolution_supports_missing_leaf_and_parent() {
        let dir = tempfile::tempdir().unwrap();
        let root = WorkspaceRoot::new(dir.path()).unwrap();
        let target = root.resolve_destination(Path::new("new/nested/file.txt")).unwrap();
        assert!(!target.exists());
        assert!(target.absolute().ends_with("new/nested/file.txt"));
    }

    #[test]
    fn rejects_parent_traversal_and_absolute_escape() {
        let dir = tempfile::tempdir().unwrap();
        let root = WorkspaceRoot::new(dir.path()).unwrap();
        assert!(matches!(root.resolve_destination(Path::new("../escape")), Err(EngineError::InvalidWorkspacePath(_))));
        let outside = tempfile::tempdir().unwrap();
        assert!(matches!(
            root.resolve_existing(outside.path()),
            Err(EngineError::OutsideWorkspace(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape_for_existing_and_destination_paths() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret"), b"x").unwrap();
        symlink(outside.path(), dir.path().join("escape")).unwrap();
        let root = WorkspaceRoot::new(dir.path()).unwrap();
        assert!(matches!(root.resolve_existing(Path::new("escape/secret")), Err(EngineError::OutsideWorkspace(_))));
        assert!(matches!(root.resolve_destination(Path::new("escape/new.txt")), Err(EngineError::OutsideWorkspace(_))));
    }

    #[test]
    fn resolves_missing_suffix_without_consulting_sibling_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = WorkspaceRoot::new(dir.path()).unwrap();
        fs::create_dir(dir.path().join("nested")).unwrap();
        let target = root.resolve_destination(Path::new("new/nested/file.txt")).unwrap();
        assert_eq!(target.relative(), Path::new("new/nested/file.txt"));
        assert!(target.absolute().starts_with(root.path()));
        assert!(target.absolute().ends_with(Path::new("new/nested/file.txt")));
    }

    #[test]
    fn permissions_are_independent_and_remote_git_implies_git() {
        let mut policy = WorkspacePolicy::read_only();
        assert!(policy.require(Capability::Read).is_ok());
        assert!(policy.require(Capability::Write).is_err());
        policy.remote_git = true;
        assert!(policy.require(Capability::RemoteGit).is_err());
        policy.git = true;
        assert!(policy.require(Capability::RemoteGit).is_ok());
    }
}
