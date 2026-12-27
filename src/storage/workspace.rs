//
//   workspace.rs
//   guitar_pro_mcp::storage::workspace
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

//! The directory the server is allowed to use.

use std::fmt;
use std::path::{Path, PathBuf};

use super::StorageError;

/// The only directory whose files the server reads and writes.
#[derive(Debug, Clone)]
pub(crate) struct Workspace {
    /// Canonical, so that it can be compared with other canonical paths.
    root: PathBuf,
}

/// The path of a file that has been checked to be inside the workspace.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct WorkspacePath {
    absolute: PathBuf,
    relative: PathBuf,
}

impl Workspace {
    /// Opens the workspace.
    ///
    /// # Errors
    ///
    /// Fails if `directory` is missing or is not a directory.
    pub(crate) fn open(directory: &Path) -> Result<Self, StorageError> {
        let failed = |source| StorageError::Workspace {
            path: directory.display().to_string(),
            source,
        };
        let root = directory
            .canonicalize()
            .map_err(|error| failed(Some(error)))?;
        if root.is_dir() {
            Ok(Self { root })
        } else {
            Err(failed(None))
        }
    }

    /// Resolves the path of an existing file, given relative to the workspace or absolute.
    ///
    /// # Errors
    ///
    /// Fails if the file is missing, is not a file, or is outside the workspace, also through a
    /// symbolic link.
    pub(crate) fn existing_file(&self, path: &str) -> Result<WorkspacePath, StorageError> {
        let resolved = self.resolve(path, |path| StorageError::NotFound { path })?;
        if resolved.absolute.is_file() {
            Ok(resolved)
        } else {
            Err(StorageError::NotAFile {
                path: path.to_owned(),
            })
        }
    }

    /// Resolves the path of a file that is to be written. The file may exist already.
    ///
    /// # Errors
    ///
    /// Fails if the folder is missing or the path leads outside the workspace.
    pub(crate) fn target_file(&self, path: &str) -> Result<WorkspacePath, StorageError> {
        let absolute = self.root.join(path);
        let not_a_file = || StorageError::NotAFile {
            path: path.to_owned(),
        };
        // Also covers a link whose target is missing: the target would be created by the write.
        if absolute.symlink_metadata().is_ok() {
            let resolved = self.resolve(path, |path| StorageError::OutsideWorkspace { path })?;
            return if resolved.absolute.is_dir() {
                Err(not_a_file())
            } else {
                Ok(resolved)
            };
        }
        let name = absolute.file_name().ok_or_else(not_a_file)?;
        let folder = absolute.parent().ok_or_else(not_a_file)?;
        let shown = Path::new(path)
            .parent()
            .map(|folder| folder.display().to_string());
        let shown = shown.unwrap_or_default();
        let folder = self
            .resolve(&folder.to_string_lossy(), |_| StorageError::MissingFolder {
                folder: shown,
            })
            .map_err(|error| match error {
                StorageError::OutsideWorkspace { .. } => StorageError::OutsideWorkspace {
                    path: path.to_owned(),
                },
                other => other,
            })?;
        Ok(WorkspacePath {
            absolute: folder.absolute.join(name),
            relative: folder.relative.join(name),
        })
    }

    /// Resolves a folder in the workspace; an empty path is the workspace itself.
    ///
    /// # Errors
    ///
    /// Fails if the folder is missing or outside the workspace.
    pub(crate) fn folder(&self, path: &str) -> Result<WorkspacePath, StorageError> {
        let missing = |folder| StorageError::MissingFolder { folder };
        let resolved = self.resolve(path, missing)?;
        if resolved.absolute.is_dir() {
            Ok(resolved)
        } else {
            Err(missing(path.to_owned()))
        }
    }

    /// The path of a directory entry relative to the workspace, without following links.
    pub(crate) fn relative(&self, path: &Path) -> Option<String> {
        let relative = path.strip_prefix(&self.root).ok()?.to_owned();
        Some(
            WorkspacePath {
                absolute: path.to_owned(),
                relative,
            }
            .to_string(),
        )
    }

    /// Follows all links and checks that the result is inside the workspace. `missing` makes the
    /// error for a path inside the workspace that does not exist.
    fn resolve(
        &self,
        path: &str,
        missing: impl FnOnce(String) -> StorageError,
    ) -> Result<WorkspacePath, StorageError> {
        let outside = || StorageError::OutsideWorkspace {
            path: path.to_owned(),
        };
        let joined = self.root.join(path);
        let Ok(absolute) = joined.canonicalize() else {
            // For a missing file, the closest existing folder decides whether it would be inside.
            let existing = joined
                .ancestors()
                .find_map(|ancestor| ancestor.canonicalize().ok());
            let inside = existing.is_some_and(|existing| existing.starts_with(&self.root));
            return Err(if inside {
                missing(path.to_owned())
            } else {
                outside()
            });
        };
        let relative = absolute
            .strip_prefix(&self.root)
            .map_err(|_| outside())?
            .to_owned();
        Ok(WorkspacePath { absolute, relative })
    }
}

impl WorkspacePath {
    pub(crate) fn absolute(&self) -> &Path {
        &self.absolute
    }
}

/// Shows the path relative to the workspace, with `/` on every system.
impl fmt::Display for WorkspacePath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut separator = "";
        for part in &self.relative {
            write!(formatter, "{separator}{}", part.to_string_lossy())?;
            separator = "/";
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        workspace: Workspace,
        folder: tempfile::TempDir,
    }

    /// `ws/` is the workspace, `other/` is next to it. Both contain `song.gp5`.
    fn fixture() -> Fixture {
        let folder = tempfile::tempdir().unwrap();
        for name in ["ws", "ws/live", "other"] {
            std::fs::create_dir(folder.path().join(name)).unwrap();
        }
        for name in ["ws/song.gp5", "ws/live/b.gp", "other/song.gp5"] {
            std::fs::write(folder.path().join(name), name).unwrap();
        }
        let workspace = Workspace::open(&folder.path().join("ws")).unwrap();
        Fixture { workspace, folder }
    }

    #[test]
    fn opens_only_directories() {
        let fixture = fixture();
        for path in ["missing", "ws/song.gp5"] {
            let error = Workspace::open(&fixture.folder.path().join(path)).unwrap_err();
            assert!(
                matches!(error, StorageError::Workspace { .. }),
                "{path}: {error}"
            );
        }
    }

    #[test]
    fn resolves_relative_and_absolute_paths_inside() {
        let fixture = fixture();
        let absolute = fixture.folder.path().join("ws/live/b.gp");
        for path in [
            "live/b.gp",
            "./live/../live/b.gp",
            absolute.to_str().unwrap(),
        ] {
            let found = fixture.workspace.existing_file(path).unwrap();
            assert_eq!(found.to_string(), "live/b.gp");
            assert_eq!(
                std::fs::read_to_string(found.absolute()).unwrap(),
                "ws/live/b.gp"
            );
        }
    }

    #[test]
    fn rejects_paths_outside_the_workspace() {
        let fixture = fixture();
        let absolute = fixture.folder.path().join("other/song.gp5");
        for path in [
            "../other/song.gp5",
            absolute.to_str().unwrap(),
            "/etc/hosts",
            "../missing.gp5",
        ] {
            let error = fixture.workspace.existing_file(path).unwrap_err();
            assert!(
                matches!(error, StorageError::OutsideWorkspace { .. }),
                "{path}: {error}"
            );
            let error = fixture.workspace.target_file(path).unwrap_err();
            assert!(
                matches!(error, StorageError::OutsideWorkspace { .. }),
                "{path}: {error}"
            );
        }
    }

    #[test]
    fn reports_missing_files_and_folders() {
        let fixture = fixture();
        let missing = |path| fixture.workspace.existing_file(path).unwrap_err();
        assert!(matches!(missing("nope.gp5"), StorageError::NotFound { .. }));
        assert!(matches!(missing("live"), StorageError::NotAFile { .. }));
        assert!(matches!(missing(""), StorageError::NotAFile { .. }));
        let target = |path| fixture.workspace.target_file(path).unwrap_err();
        assert_eq!(
            target("new/song.gp5").to_string(),
            "the folder new does not exist"
        );
        assert!(matches!(target("live"), StorageError::NotAFile { .. }));
        assert!(matches!(target("live/.."), StorageError::NotAFile { .. }));
        assert!(!fixture.folder.path().join("ws/new").exists());
    }

    #[test]
    fn resolves_new_and_existing_targets() {
        let fixture = fixture();
        for path in ["new.gp5", "live/new.gp5", "song.gp5"] {
            assert_eq!(
                fixture.workspace.target_file(path).unwrap().to_string(),
                path
            );
        }
    }

    #[test]
    fn resolves_folders() {
        let fixture = fixture();
        assert_eq!(fixture.workspace.folder("").unwrap().to_string(), "");
        assert_eq!(
            fixture.workspace.folder("live").unwrap().to_string(),
            "live"
        );
        assert!(matches!(
            fixture.workspace.folder("../other"),
            Err(StorageError::OutsideWorkspace { .. })
        ));
        assert!(matches!(
            fixture.workspace.folder("nope"),
            Err(StorageError::MissingFolder { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_that_lead_outside() {
        use std::os::unix::fs::symlink;
        let fixture = fixture();
        let root = fixture.folder.path();
        symlink(root.join("other/song.gp5"), root.join("ws/link.gp5")).unwrap();
        symlink(root.join("other"), root.join("ws/folder")).unwrap();
        symlink(root.join("other/missing.gp5"), root.join("ws/dangling.gp5")).unwrap();
        for path in ["link.gp5", "folder/song.gp5"] {
            let error = fixture.workspace.existing_file(path).unwrap_err();
            assert!(
                matches!(error, StorageError::OutsideWorkspace { .. }),
                "{path}: {error}"
            );
        }
        for path in [
            "link.gp5",
            "folder/new.gp5",
            "folder/song.gp5",
            "dangling.gp5",
        ] {
            let error = fixture.workspace.target_file(path).unwrap_err();
            assert!(
                matches!(error, StorageError::OutsideWorkspace { .. }),
                "{path}: {error}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn follows_links_that_stay_inside() {
        let fixture = fixture();
        let root = fixture.folder.path();
        std::os::unix::fs::symlink(root.join("ws/song.gp5"), root.join("ws/link.gp5")).unwrap();
        assert_eq!(
            fixture
                .workspace
                .existing_file("link.gp5")
                .unwrap()
                .to_string(),
            "song.gp5"
        );
        assert_eq!(
            fixture
                .workspace
                .target_file("link.gp5")
                .unwrap()
                .to_string(),
            "song.gp5"
        );
    }
}
