// SPDX-License-Identifier: MIT
// Copyright (c) 2026 StarTuz

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    /// Suggested recommendation for extraction based on classification
    pub recommended: bool,
}

/// One row in a browsable archive tree. Synthesised from entry paths so that
/// archives without explicit directory records still produce a usable tree.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchiveNode {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
    /// Index into the `entries` slice this was built from, when a real entry
    /// exists. `None` for synthesised parent directories.
    pub entry_index: Option<usize>,
}

/// Build sorted tree rows for an archive, inserting synthetic parent
/// directories for any path whose ancestors have no entry of their own.
///
/// Callers render only the rows whose ancestors are expanded — building a
/// widget per entry does not scale, as scenery archives reach 70k+ entries.
pub fn build_archive_nodes(entries: &[ArchiveEntry]) -> Vec<ArchiveNode> {
    // BTreeMap keeps paths sorted, which also guarantees parents precede children.
    let mut map: std::collections::BTreeMap<String, (bool, Option<usize>)> =
        std::collections::BTreeMap::new();

    for (i, e) in entries.iter().enumerate() {
        let path = e.path.trim_end_matches('/').to_string();
        if path.is_empty() {
            continue;
        }

        let comps: Vec<&str> = path.split('/').collect();
        let mut acc = String::new();
        for c in &comps[..comps.len().saturating_sub(1)] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(c);
            let ancestor = map.entry(acc.clone()).or_insert((true, None));
            ancestor.0 = true;
        }

        let node = map.entry(path).or_insert((e.is_dir, None));
        node.0 = node.0 || e.is_dir;
        if node.1.is_none() {
            node.1 = Some(i);
        }
    }

    map.into_iter()
        .map(|(path, (is_dir, entry_index))| {
            let depth = path.matches('/').count();
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            ArchiveNode {
                path,
                name,
                is_dir,
                depth,
                entry_index,
            }
        })
        .collect()
}

pub struct UnifiedArchiveReader;

impl UnifiedArchiveReader {
    pub fn list_contents(path: &Path) -> Result<Vec<ArchiveEntry>> {
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .ok_or_else(|| anyhow!("No file extension found"))?;

        match extension.as_str() {
            "zip" => Self::list_zip(path),
            "7z" => Self::list_7z(path),
            "rar" => Self::list_rar(path),
            _ => Err(anyhow!("Unsupported archive format: {}", extension)),
        }
    }

    fn list_zip(path: &Path) -> Result<Vec<ArchiveEntry>> {
        let file = std::fs::File::open(path)?;
        let mut archive = zip::ZipArchive::new(file)?;
        let mut entries = Vec::new();

        for i in 0..archive.len() {
            let file = archive.by_index(i)?;
            entries.push(ArchiveEntry {
                path: file.name().to_string(),
                is_dir: file.is_dir(),
                size: file.size(),
                recommended: Self::is_recommended_path(file.name()),
            });
        }

        Ok(entries)
    }

    fn list_7z(path: &Path) -> Result<Vec<ArchiveEntry>> {
        let mut entries = Vec::new();
        let reader = sevenz_rust2::SevenZReader::open(path, sevenz_rust2::Password::empty())
            .map_err(|e| anyhow!("Failed to open 7z: {}", e))?;

        for entry in &reader.archive().files {
            entries.push(ArchiveEntry {
                path: entry.name().to_string(),
                is_dir: entry.is_directory(),
                size: entry.size(),
                recommended: Self::is_recommended_path(entry.name()),
            });
        }
        Ok(entries)
    }

    fn list_rar(path: &Path) -> Result<Vec<ArchiveEntry>> {
        let mut entries = Vec::new();
        let open_archive = unrar::Archive::new(path)
            .open_for_listing()
            .map_err(|e| anyhow!("Failed to open RAR: {:?}", e))?;

        for header in open_archive {
            let header = header.map_err(|e| anyhow!("RAR entry error: {:?}", e))?;
            let name = header.filename.to_string_lossy().to_string();
            entries.push(ArchiveEntry {
                path: name.clone(),
                is_dir: header.is_directory(),
                size: header.unpacked_size,
                recommended: Self::is_recommended_path(&name),
            });
        }

        Ok(entries)
    }

    fn is_recommended_path(path: &str) -> bool {
        let lower = path.to_lowercase();

        // Exclude junk
        if lower.contains("__macosx")
            || lower.contains(".ds_store")
            || lower.contains("thumbs.db")
            || lower.ends_with(".zip")
            || lower.ends_with(".7z")
            || lower.ends_with(".rar")
        {
            return false;
        }

        // Recommend core addon files/folders
        if lower.ends_with("apt.dat")
            || lower.ends_with(".dsf")
            || lower.ends_with(".acf")
            || lower.ends_with(".xpl")
        {
            return true;
        }

        // Folders that often represent the root of an addon
        let parts: Vec<&str> = lower.split('/').collect();
        for part in parts {
            if part == "scripts"
                || part == "pythonplugins"
                || part == "objects"
                || part == "earth nav data"
            {
                return true;
            }
        }

        // By default, recommend most things unless they look like top-level readme/license strings
        if lower.ends_with("readme.txt")
            || lower.ends_with("license.txt")
            || lower.ends_with("instructions.txt")
        {
            return false;
        }

        // If it's a directory and looks like an ICAO or brand name, it might be a good root.
        // But for now, let's keep it simple: recommend unless it's junk.
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, is_dir: bool) -> ArchiveEntry {
        ArchiveEntry {
            path: path.to_string(),
            is_dir,
            size: 0,
            recommended: true,
        }
    }

    #[test]
    fn synthesises_missing_parent_directories() {
        // 7z archives frequently omit directory records entirely.
        let entries = vec![entry("pack/Earth nav data/+40+000/x.dsf", false)];
        let nodes = build_archive_nodes(&entries);

        let paths: Vec<&str> = nodes.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "pack",
                "pack/Earth nav data",
                "pack/Earth nav data/+40+000",
                "pack/Earth nav data/+40+000/x.dsf",
            ]
        );

        // Synthesised ancestors are directories with no backing entry.
        assert!(nodes[0].is_dir && nodes[0].entry_index.is_none());
        assert!(nodes[1].is_dir && nodes[1].entry_index.is_none());
        assert!(nodes[2].is_dir && nodes[2].entry_index.is_none());
        assert!(!nodes[3].is_dir && nodes[3].entry_index == Some(0));
    }

    #[test]
    fn parents_always_precede_children_and_depth_is_correct() {
        let entries = vec![
            entry("b/deep/file.obj", false),
            entry("a.txt", false),
            entry("b/other.obj", false),
        ];
        let nodes = build_archive_nodes(&entries);

        for (i, node) in nodes.iter().enumerate() {
            assert_eq!(node.depth, node.path.matches('/').count());
            if let Some(parent) = node.path.rsplit_once('/').map(|(p, _)| p) {
                let parent_pos = nodes.iter().position(|n| n.path == parent);
                assert!(
                    parent_pos.is_some_and(|p| p < i),
                    "parent {parent:?} must exist and precede {:?}",
                    node.path
                );
            }
        }
    }

    #[test]
    fn trailing_slash_directory_records_are_not_duplicated() {
        // Zip lists directories with a trailing slash; the file under it must
        // not produce a second, separate node for the same directory.
        let entries = vec![entry("pack/", true), entry("pack/thing.obj", false)];
        let nodes = build_archive_nodes(&entries);

        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].path, "pack");
        assert!(nodes[0].is_dir);
        assert_eq!(nodes[0].entry_index, Some(0));
        assert_eq!(nodes[0].name, "pack");
        assert_eq!(nodes[1].path, "pack/thing.obj");
    }

    #[test]
    fn a_path_used_as_a_parent_is_marked_directory() {
        // Entry claims to be a file, but something lives beneath it.
        let entries = vec![entry("thing", false), entry("thing/child.obj", false)];
        let nodes = build_archive_nodes(&entries);

        assert_eq!(nodes[0].path, "thing");
        assert!(nodes[0].is_dir, "must be treated as a directory");
    }
}
