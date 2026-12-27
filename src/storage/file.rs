//
//   file.rs
//   guitar_pro_mcp::storage::file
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

//! Reading and writing whole files.

use super::StorageError;
use super::format::FileKind;
use super::workspace::WorkspacePath;
use std::io::{Read, Write};

/// The largest file the server loads.
pub(crate) const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// The largest MuseScore file the server loads. The crate refuses larger ones.
const MAX_MUSESCORE_BYTES: u64 = 32 * 1024 * 1024;

/// Reads a song file, with the size limit for its extension.
///
/// # Errors
///
/// Fails like [`read`].
pub(crate) fn read_song(path: &WorkspacePath) -> Result<Vec<u8>, StorageError> {
    let limit = match FileKind::from_extension(path.absolute()) {
        Some(FileKind::MuseScore) => MAX_MUSESCORE_BYTES,
        _ => MAX_FILE_BYTES,
    };
    read(path, limit)
}

/// What to do if the target of a write exists already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Existing {
    Refuse,
    Replace,
}

/// Reads a file of at most `limit` bytes.
///
/// # Errors
///
/// Fails if the file is larger, without loading it, or if it cannot be read.
pub(crate) fn read(path: &WorkspacePath, limit: u64) -> Result<Vec<u8>, StorageError> {
    let failed = |source| StorageError::Read {
        path: path.to_string(),
        source,
    };
    let too_large = |size| StorageError::TooLarge {
        path: path.to_string(),
        size,
        limit,
    };
    let file = std::fs::File::open(path.absolute()).map_err(failed)?;
    let size = file.metadata().map_err(failed)?.len();
    if size > limit {
        return Err(too_large(size));
    }
    let mut bytes = Vec::new();
    // The file may grow while it is read.
    let read = file
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if read as u64 > limit {
        Err(too_large(read as u64))
    } else {
        Ok(bytes)
    }
}

/// Writes a file in one step: at any time, the target is either complete or unchanged.
///
/// # Errors
///
/// Fails if the target exists and `existing` is [`Existing::Refuse`], or if it cannot be written.
pub(crate) fn write(
    path: &WorkspacePath,
    bytes: &[u8],
    existing: Existing,
) -> Result<(), StorageError> {
    let failed = |source| StorageError::Write {
        path: path.to_string(),
        source,
    };
    let folder = path.absolute().parent().unwrap_or(path.absolute());
    let old = std::fs::metadata(path.absolute()).ok();
    let mut builder = tempfile::Builder::new();
    builder.prefix(".guitar-pro-mcp-").suffix(".tmp");
    // Temporary files are readable by their owner only, which is wrong for the final file.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut file = builder.tempfile_in(folder).map_err(failed)?;
    if let Some(old) = old {
        file.as_file()
            .set_permissions(old.permissions())
            .map_err(failed)?;
    }
    file.write_all(bytes).map_err(failed)?;
    file.as_file().sync_all().map_err(failed)?;
    let persisted = match existing {
        Existing::Replace => file.persist(path.absolute()),
        Existing::Refuse => match file.persist_noclobber(path.absolute()) {
            // Some file systems, such as exFAT, cannot create a file only if it is new.
            Err(error) if !path.absolute().exists() => error.file.persist(path.absolute()),
            other => other,
        },
    };
    match persisted {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(StorageError::Exists {
                path: path.to_string(),
            })
        }
        Err(error) => Err(failed(error.error)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::workspace::Workspace;
    use super::*;

    fn target(folder: &tempfile::TempDir, name: &str) -> WorkspacePath {
        Workspace::open(folder.path())
            .unwrap()
            .target_file(name)
            .unwrap()
    }

    fn names(folder: &tempfile::TempDir) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn refuses_a_file_above_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let path = target(&folder, "big.gp5");
        // Windows reserves the space on disk, so the file cannot be much larger. The error has the
        // full size only if the file was not loaded.
        std::fs::File::create(path.absolute())
            .unwrap()
            .set_len(1 << 30)
            .unwrap();
        let error = read(&path, MAX_FILE_BYTES).unwrap_err().to_string();
        assert_eq!(error, "big.gp5 has 1024 MB, but the limit is 64 MB");
    }

    #[test]
    fn has_a_lower_limit_for_musescore_files() {
        let folder = tempfile::tempdir().unwrap();
        for (name, limit) in [("a.mscz", 32), ("a.gp", 64)] {
            let path = target(&folder, name);
            let file = std::fs::File::create(path.absolute()).unwrap();
            file.set_len((limit << 20) + 1).unwrap();
            let error = read_song(&path).unwrap_err().to_string();
            assert!(
                error.ends_with(&format!("the limit is {limit} MB")),
                "{error}"
            );
        }
        std::fs::write(target(&folder, "b.mscz").absolute(), b"x").unwrap();
        assert_eq!(read_song(&target(&folder, "b.mscz")).unwrap(), b"x");
    }

    #[test]
    fn reads_a_file_of_exactly_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let path = target(&folder, "a.gp5");
        std::fs::write(path.absolute(), b"1234").unwrap();
        assert_eq!(read(&path, 4).unwrap(), b"1234");
        assert!(matches!(
            read(&path, 3),
            Err(StorageError::TooLarge {
                size: 4,
                limit: 3,
                ..
            })
        ));
    }

    #[test]
    fn creates_a_new_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = target(&folder, "new.gp5");
        write(&path, b"music", Existing::Refuse).unwrap();
        assert_eq!(std::fs::read(path.absolute()).unwrap(), b"music");
        assert_eq!(names(&folder), ["new.gp5"], "no temporary file remains");
    }

    #[test]
    fn replaces_an_existing_file_only_if_asked() {
        let folder = tempfile::tempdir().unwrap();
        let path = target(&folder, "a.gp5");
        std::fs::write(path.absolute(), b"old").unwrap();
        assert!(matches!(
            write(&path, b"new", Existing::Refuse),
            Err(StorageError::Exists { .. })
        ));
        assert_eq!(std::fs::read(path.absolute()).unwrap(), b"old");
        assert_eq!(names(&folder), ["a.gp5"]);
        write(&path, b"new", Existing::Replace).unwrap();
        assert_eq!(std::fs::read(path.absolute()).unwrap(), b"new");
        assert_eq!(names(&folder), ["a.gp5"]);
    }

    #[cfg(unix)]
    #[test]
    fn gives_files_normal_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let mode = |path: &WorkspacePath| {
            std::fs::metadata(path.absolute())
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        let plain = target(&folder, "plain");
        std::fs::write(plain.absolute(), b"").unwrap();
        let path = target(&folder, "a.gp5");
        write(&path, b"1", Existing::Refuse).unwrap();
        assert_eq!(
            mode(&path),
            mode(&plain),
            "a new file is like any other new file"
        );
        std::fs::set_permissions(path.absolute(), std::fs::Permissions::from_mode(0o664)).unwrap();
        write(&path, b"2", Existing::Replace).unwrap();
        assert_eq!(mode(&path), 0o664, "a replaced file keeps its permissions");
    }

    #[cfg(unix)]
    #[test]
    fn leaves_the_old_file_if_writing_fails() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = target(&folder, "a.gp5");
        std::fs::write(path.absolute(), b"old").unwrap();
        let set_mode = |mode| {
            std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(mode)).unwrap()
        };
        set_mode(0o555);
        let result = write(&path, b"new", Existing::Replace);
        set_mode(0o755);
        assert!(matches!(result, Err(StorageError::Write { .. })));
        assert_eq!(std::fs::read(path.absolute()).unwrap(), b"old");
        assert_eq!(names(&folder), ["a.gp5"]);
    }
}
