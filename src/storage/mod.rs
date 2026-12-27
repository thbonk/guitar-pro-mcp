//
//   mod.rs
//   guitar_pro_mcp::storage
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

//! Files: path checks, listing, format detection, loading and saving.

mod archive;
mod codec;
mod detect;
mod error;
mod file;
mod format;
mod listing;
mod metadata;
mod workspace;

pub(crate) use archive::{ArchiveEntry, OTHER_FILE, file_kind};
pub(crate) use codec::{Encoded, decode, encode};
pub(crate) use error::{CodecError, StorageError};
pub(crate) use file::{Existing, read, read_song, write};
pub(crate) use format::extension_list;
pub(crate) use format::{FileFormat, FileKind, Gp4Version, Gp5Version};
pub(crate) use listing::find_songs;
pub(crate) use metadata::{Metadata, change_metadata};
pub(crate) use workspace::{Workspace, WorkspacePath};
