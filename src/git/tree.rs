//! Listing the files of a commit ("Tree" mode) and reading file contents.

use std::collections::BTreeMap;

use super::{Oid, Repo, Result};

/// Lists every file in the tree of `id` (repository-relative paths, sorted).
pub fn list_files(repo: &Repo, id: Oid) -> Result<Vec<String>> {
    let out = if id.is_local_changes() {
        repo.run(["ls-files", "-z", "--full-name"])?
    } else {
        repo.run([
            "ls-tree",
            "-r",
            "-z",
            "--full-tree",
            "--name-only",
            &id.to_hex(),
        ])?
    };
    let mut files: Vec<String> = out
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// Contents of a file as it is in commit `id`; the pseudo ids read from the
/// working tree or the index.
pub fn read_file(repo: &Repo, id: Oid, path: &str) -> Result<Vec<u8>> {
    if id == Oid::WORKTREE {
        let root = repo.work_tree().unwrap_or(repo.cwd());
        return Ok(std::fs::read(root.join(path))?);
    }
    let spec = if id == Oid::INDEX {
        format!(":0:{path}")
    } else {
        format!("{id}:{path}")
    };
    repo.run(["cat-file", "--textconv", &spec])
        .or_else(|_| repo.run(["cat-file", "blob", &spec]))
}

/// Heuristic used by git: a NUL byte in the first 8000 bytes means binary.
#[must_use]
pub fn is_binary(data: &[u8]) -> bool {
    data.iter().take(8000).any(|&b| b == 0)
}

/// A node of the directory tree shown in the file list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// Full repository-relative path (directories end without a slash).
    pub path: String,
    /// Nesting depth (0 = top level).
    pub depth: usize,
    pub is_dir: bool,
}

/// A directory while building the tree.
#[derive(Default)]
struct Node {
    dirs: BTreeMap<String, Node>,
    files: Vec<String>,
}

impl Node {
    /// Appends this directory's entries depth-first, subdirectories first.
    fn walk(&self, prefix: &str, depth: usize, out: &mut Vec<TreeEntry>) {
        for (name, child) in &self.dirs {
            let path = format!("{prefix}{name}");
            out.push(TreeEntry {
                path: path.clone(),
                depth,
                is_dir: true,
            });
            child.walk(&format!("{path}/"), depth + 1, out);
        }
        for name in &self.files {
            out.push(TreeEntry {
                path: format!("{prefix}{name}"),
                depth,
                is_dir: false,
            });
        }
    }
}

/// Turns a sorted list of file paths into a depth-first list of directories
/// and files, directories first at each level like gitk's tree view.
#[must_use]
pub fn build_tree(files: &[String]) -> Vec<TreeEntry> {
    let mut root = Node::default();
    for f in files {
        let mut node = &mut root;
        let mut parts = f.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                node.files.push(part.to_owned());
            } else {
                node = node.dirs.entry(part.to_owned()).or_default();
            }
        }
    }
    let mut out = Vec::new();
    root.walk("", 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_nested_tree() {
        let files = ["README", "src/a.rs", "src/ui/b.rs", "Cargo.toml"].map(String::from);
        let tree = build_tree(&files);
        let shown: Vec<_> = tree
            .iter()
            .map(|e| {
                format!(
                    "{}{}{}",
                    "  ".repeat(e.depth),
                    e.path,
                    if e.is_dir { "/" } else { "" }
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                "src/",
                "  src/ui/",
                "    src/ui/b.rs",
                "  src/a.rs",
                "README",
                "Cargo.toml"
            ]
        );
    }

    #[test]
    fn binary_detection() {
        assert!(is_binary(b"ab\0c"));
        assert!(!is_binary(b"text"));
    }
}
