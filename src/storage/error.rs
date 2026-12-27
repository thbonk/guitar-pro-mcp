//
//   error.rs
//   guitar_pro_mcp::storage::error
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

//! What can go wrong with files.

use std::io;

use super::detect::Unsupported;
use super::format::FileKind;

/// An error of the storage layer. Paths are given as the client wrote them or relative to the
/// workspace.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StorageError {
    #[error("the workspace {path} is not an accessible directory")]
    Workspace {
        path: String,
        #[source]
        source: Option<io::Error>,
    },
    #[error("{path} is outside the workspace")]
    OutsideWorkspace { path: String },
    #[error("the file {path} does not exist")]
    NotFound { path: String },
    #[error("the folder {folder} does not exist")]
    MissingFolder { folder: String },
    #[error("{path} is not a file")]
    NotAFile { path: String },
    #[error("the file {path} already exists")]
    Exists { path: String },
    #[error("{path} has {}, but the limit is {}", megabytes(*.size), megabytes(*.limit))]
    TooLarge { path: String, size: u64, limit: u64 },
    #[error("cannot read {path}: {source}")]
    Read { path: String, source: io::Error },
    #[error("cannot write {path}: {source}")]
    Write { path: String, source: io::Error },
}

/// Why bytes cannot be turned into a song or the other way round.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CodecError {
    #[error(transparent)]
    Unsupported(#[from] Unsupported),
    #[error("the content takes more than {} unpacked", megabytes(*.limit))]
    TooMuchContent { limit: u64 },
    #[error("the {format} file is damaged: {reason}")]
    Damaged { format: FileKind, reason: String },
    #[error("the archive cannot be written: {reason}")]
    Archive { reason: String },
    #[error("the metadata cannot be changed: {reason}")]
    Metadata { reason: String },
    #[error("the song cannot be written as {format}: {reason}")]
    Encode { format: FileKind, reason: String },
}

/// A size in MB with one decimal, without the decimal if it is zero.
fn megabytes(bytes: u64) -> String {
    let tenths = bytes.saturating_mul(10).div_ceil(1024 * 1024);
    match tenths % 10 {
        0 => format!("{} MB", tenths / 10),
        rest => format!("{}.{rest} MB", tenths / 10),
    }
}
