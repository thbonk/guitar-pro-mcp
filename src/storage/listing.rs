//
//   listing.rs
//   guitar_pro_mcp::storage::listing
//
//   Created by Thomas Bonk on 2026-12-27.
//   Copyright 2026 Thomas Bonk <thomas@meandmymac.de>
//
//   Licensed under the Apache License, Version 2.0 (the "License");
//   you may not use this file except in compliance with the License.
//   You may obtain a copy of the License at
//
//       http://www.apache.org/licenses/LICENSE-2.0
//
//   Unless required by applicable law or agreed to in writing, software
//   distributed under the License is distributed on an "AS IS" BASIS,
//   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//   See the License for the specific language governing permissions and
//   limitations under the License.
//

//! Finds the song files in the workspace.

use std::io::Read;
use std::path::Path;

use super::StorageError;
use super::format::FileKind;
use super::workspace::{Workspace, WorkspacePath};

/// A song file as found on disk. The format is guessed from the extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SongFile {
    pub(crate) path: String,
    pub(crate) kind: FileKind,
    pub(crate) bytes: u64,
}

/// The result of a search.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    /// Sorted by path.
    pub(crate) files: Vec<SongFile>,
    /// Whether the search ended early because the folder has too many entries.
    pub(crate) incomplete: bool,
}

/// Finds all song files in `folder` and its subfolders whose name contains `name` in any case.
///
/// Hidden files and folders and links to folders are skipped. The search ends after `max_entries`
/// files and folders, so that a workspace such as a home directory does not block the server.
///
/// # Errors
///
/// Fails if `folder` itself cannot be read. Unreadable subfolders are skipped.
pub(crate) fn find_songs(
    workspace: &Workspace,
    folder: &WorkspacePath,
    name: Option<&str>,
    max_entries: usize,
) -> Result<Listing, StorageError> {
    let mut listing = Listing::default();
    let name = name.map(str::to_lowercase);
    let failed = |source| StorageError::Read {
        path: folder.to_string(),
        source,
    };
    // Reported here, because the loop below skips folders it cannot read.
    std::fs::read_dir(folder.absolute()).map_err(failed)?;
    let mut folders = vec![folder.absolute().to_owned()];
    let mut entries = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str().filter(|name| !name.starts_with('.')) else {
                continue;
            };
            if entries == max_entries {
                listing.incomplete = true;
                folders.clear();
                break;
            }
            entries += 1;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                folders.push(entry.path());
            } else if name
                .as_ref()
                .is_none_or(|name| file_name.to_lowercase().contains(name))
            {
                listing.files.extend(song_file(workspace, &entry.path()));
            }
        }
    }
    listing.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(listing)
}

/// Describes the file at `path` if it is a song file inside the workspace.
fn song_file(workspace: &Workspace, path: &Path) -> Option<SongFile> {
    let kind = FileKind::from_extension(path)?;
    // Links to places outside fail here, and links to folders are no files.
    workspace.existing_file(path.to_str()?).ok()?;
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("xml"))
    {
        let mut start = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(4096)
            .read_to_end(&mut start)
            .ok()?;
        let start = String::from_utf8_lossy(&start);
        if !["<score-partwise", "<score-timewise"]
            .iter()
            .any(|root| start.contains(root))
        {
            return None;
        }
    }
    let bytes = std::fs::metadata(path).ok()?.len();
    Some(SongFile {
        path: workspace.relative(path)?,
        kind,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(files: &[(&str, &str)]) -> (tempfile::TempDir, Workspace) {
        let folder = tempfile::tempdir().unwrap();
        for (name, content) in files {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        let workspace = Workspace::open(folder.path()).unwrap();
        (folder, workspace)
    }

    fn paths(workspace: &Workspace, folder: &str, name: Option<&str>) -> Vec<String> {
        let folder = workspace.folder(folder).unwrap();
        let listing = find_songs(workspace, &folder, name, 1000).unwrap();
        listing.files.into_iter().map(|file| file.path).collect()
    }

    #[test]
    fn finds_songs_in_subfolders_sorted_by_path() {
        let (_folder, workspace) = workspace(&[
            ("live/b.gp", "12"),
            ("a.gp5", "123"),
            ("notes.txt", ""),
            ("live/2024/c.GPX", ""),
        ]);
        assert_eq!(
            paths(&workspace, "", None),
            ["a.gp5", "live/2024/c.GPX", "live/b.gp"]
        );
        let all = find_songs(&workspace, &workspace.folder("").unwrap(), None, 1000).unwrap();
        assert_eq!(
            all.files[0],
            SongFile {
                path: "a.gp5".into(),
                kind: FileKind::Gp5,
                bytes: 3
            }
        );
        assert!(!all.incomplete);
    }

    #[test]
    fn filters_by_folder_and_name() {
        let (_folder, workspace) = workspace(&[
            ("live/Blues.gp", ""),
            ("blues in A.gp5", ""),
            ("rock.gp5", ""),
        ]);
        assert_eq!(paths(&workspace, "live", None), ["live/Blues.gp"]);
        assert_eq!(
            paths(&workspace, "", Some("BLUES")),
            ["blues in A.gp5", "live/Blues.gp"]
        );
        assert_eq!(
            paths(&workspace, "", Some("live")),
            [""; 0],
            "folders do not count as name"
        );
    }

    #[test]
    fn skips_hidden_files_and_other_xml() {
        let (_folder, workspace) = workspace(&[
            (".git/a.gp5", ""),
            (".hidden.gp5", ""),
            ("pom.xml", "<?xml version=\"1.0\"?><project/>"),
            (
                "part.xml",
                "<?xml version=\"1.0\"?>\n<!DOCTYPE score-partwise PUBLIC \"x\" \"y\">\n<score-partwise>",
            ),
            ("time.xml", "<score-timewise version=\"4.0\">"),
        ]);
        assert_eq!(paths(&workspace, "", None), ["part.xml", "time.xml"]);
    }

    #[cfg(unix)]
    #[test]
    fn skips_links_that_lead_outside() {
        use std::os::unix::fs::symlink;
        let (other, _) = workspace(&[("secret.gp5", "")]);
        let (folder, workspace) = workspace(&[("a.gp5", "")]);
        symlink(other.path(), folder.path().join("linked")).unwrap();
        symlink(
            other.path().join("secret.gp5"),
            folder.path().join("link.gp5"),
        )
        .unwrap();
        symlink(folder.path(), folder.path().join("cycle")).unwrap();
        assert_eq!(paths(&workspace, "", None), ["a.gp5"]);
    }

    #[test]
    fn stops_in_huge_folders() {
        let (_folder, workspace) = workspace(&[("a.gp5", ""), ("b.gp5", ""), ("c.gp5", "")]);
        let listing = find_songs(&workspace, &workspace.folder("").unwrap(), None, 2).unwrap();
        assert_eq!(listing.files.len(), 2);
        assert!(listing.incomplete);
    }
}
