//
//   error.rs
//   guitar_pro_mcp::mcp::error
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

//! What can go wrong in a tool.

use crate::domain::{DomainError, Loss};
use crate::storage::{CodecError, StorageError, extension_list};

/// The most losses that an error message lists.
const MAX_LOSSES: usize = 40;

/// An error of a tool call.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ToolError {
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("the work was aborted by an internal error, probably because the file is damaged")]
    Crashed,
    #[error("{path} was changed by another program since the song was opened")]
    SourceChanged { path: String },
    #[error("{path} was not replaced, because the new file would lack content of the song: {}", list(.losses))]
    WouldLose { path: String, losses: Vec<Loss> },
    #[error("cannot open {path}: {source}")]
    Unreadable {
        path: String,
        source: Box<ToolError>,
    },
}

fn list(losses: &[Loss]) -> String {
    let mut names: Vec<_> = losses
        .iter()
        .take(MAX_LOSSES)
        .map(ToString::to_string)
        .collect();
    if losses.len() > MAX_LOSSES {
        names.push(format!("and {} more", losses.len() - MAX_LOSSES));
    }
    names.join(", ")
}

impl ToolError {
    /// Names the file in errors about its content; the others name it already.
    pub(crate) fn for_file(self, path: &str) -> Self {
        match self {
            Self::Domain(DomainError::Codec(_)) | Self::Crashed => Self::Unreadable {
                path: path.to_owned(),
                source: Box::new(self),
            },
            other => other,
        }
    }

    /// What the client can do about it.
    pub(crate) fn next_step(&self) -> Option<String> {
        let step = match self {
            Self::Unreadable { source, .. } => return source.next_step(),
            Self::Domain(DomainError::UnknownSong { .. }) => {
                "list_songs shows the open songs, open_song opens a file."
            }
            Self::Domain(DomainError::TooManySongs { .. }) => "close_song closes a song.",
            Self::Domain(DomainError::UnsavedChanges { .. }) => {
                "save_song saves them; close_song with discard gives them up."
            }
            Self::Domain(DomainError::Codec(CodecError::Unsupported(_))) => {
                return Some(format!("Files that can be opened: {}.", extension_list()));
            }
            Self::Storage(
                StorageError::NotFound { .. }
                | StorageError::NotAFile { .. }
                | StorageError::MissingFolder { .. },
            ) => "list_songs shows the song files in the workspace.",
            Self::Storage(StorageError::Exists { .. }) => {
                "Set overwrite to replace it, or choose another path."
            }
            Self::SourceChanged { .. } => "Save the song to another path to keep both versions.",
            Self::WouldLose { .. } => {
                "Set accept_losses to replace it anyway, or save to another path or format."
            }
            Self::Domain(_) | Self::Storage(_) | Self::Crashed => return None,
        };
        Some(step.to_owned())
    }
}
