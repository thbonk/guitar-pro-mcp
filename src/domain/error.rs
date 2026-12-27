//
//   error.rs
//   guitar_pro_mcp::domain::error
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

//! What can go wrong with songs.

use crate::storage::{CodecError, FileKind};

/// An error of the domain layer.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DomainError {
    #[error(transparent)]
    Codec(#[from] CodecError),
    #[error("there is no open song with the id {id}")]
    UnknownSong { id: String },
    #[error("{} songs are open, which is the limit: {}", .open.len(), .open.join(", "))]
    TooManySongs { open: Vec<String> },
    /// The message names the value and the valid ones.
    #[error("{0}")]
    Invalid(String),
    #[error("the song cannot be written as {format}{}: {reason}", .place.as_deref().map(|place| format!(" because of {place}")).unwrap_or_default())]
    Unwritable {
        format: FileKind,
        place: Option<String>,
        reason: String,
    },
    #[error("the song {id} has unsaved changes")]
    UnsavedChanges { id: String },
}
