//! Folder mode: the tree of markdown files under a root directory.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

/// Directories that are never worth showing.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "dist",
    "vendor",
    "__pycache__",
];
const MAX_DEPTH: usize = 8;
/// Upper bound on files listed, so huge trees stay responsive.
const MAX_FILES: usize = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Node {
    Dir {
        name: String,
        path: PathBuf,
        children: Vec<Node>,
    },
    File {
        name: String,
        path: PathBuf,
    },
}

impl Node {
    pub(crate) fn name(&self) -> &str {
        match self {
            Node::Dir { name, .. } | Node::File { name, .. } => name,
        }
    }
}

/// The markdown files under `root`, as a tree. Hidden entries, common build
/// and dependency folders, and folders without markdown are left out.
pub(crate) fn scan(root: &Path) -> Vec<Node> {
    let mut budget = MAX_FILES;
    scan_dir(root, 0, &mut budget)
}

fn scan_dir(dir: &Path, depth: usize, budget: &mut usize) -> Vec<Node> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        // Follows symlinks, so linked folders and files are included.
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            if depth >= MAX_DEPTH || SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            let children = scan_dir(&path, depth + 1, budget);
            if !children.is_empty() {
                nodes.push(Node::Dir {
                    name,
                    path,
                    children,
                });
            }
        } else if crate::document::is_markdown(&path) {
            *budget -= 1;
            nodes.push(Node::File { name, path });
        }
    }
    nodes.sort_by(compare);
    nodes
}

/// Folders first, then case-insensitive by name.
fn compare(a: &Node, b: &Node) -> Ordering {
    let is_file = |n: &Node| matches!(n, Node::File { .. });
    is_file(a)
        .cmp(&is_file(b))
        .then_with(|| a.name().to_lowercase().cmp(&b.name().to_lowercase()))
}

/// A sensible document to show when a folder is opened.
pub(crate) fn default_document(root: &Path) -> Option<PathBuf> {
    ["README.md", "readme.md", "Readme.md", "index.md"]
        .iter()
        .map(|name| root.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_markdown_tree() {
        let root = std::env::temp_dir().join(format!("md-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["docs/guide", "empty", ".hidden", "node_modules/pkg"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in [
            "README.md",
            "b.markdown",
            "notes.txt",
            "docs/guide/Intro.md",
            "docs/a.md",
            ".hidden/secret.md",
            "node_modules/pkg/readme.md",
        ] {
            fs::write(root.join(file), "x").unwrap();
        }

        let tree = scan(&root);
        let names: Vec<_> = tree.iter().map(Node::name).collect();
        assert_eq!(names, ["docs", "b.markdown", "README.md"]);
        let Node::Dir { children, .. } = &tree[0] else {
            panic!("docs should be a folder")
        };
        let names: Vec<_> = children.iter().map(Node::name).collect();
        assert_eq!(names, ["guide", "a.md"]);
        assert_eq!(default_document(&root), Some(root.join("README.md")));
    }
}
