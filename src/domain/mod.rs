//
//   mod.rs
//   guitar_pro_mcp::domain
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

//! Songs: open songs, edits, analyses and conversions. Knows neither MCP nor the file system.

mod adapt;
pub(crate) mod analysis;
mod compare;
pub(crate) mod create;
mod document;
pub(crate) mod edit;
mod error;
mod graces;
pub(crate) mod layout;
mod library;
pub(crate) mod midi;
pub(crate) mod music;
pub(crate) mod names;
mod normal;
pub(crate) mod numbers;
pub(crate) mod save;
pub(crate) mod similes;
mod time;

pub(crate) use compare::Loss;
pub(crate) use document::{Document, Source, content_hash};
pub(crate) use error::DomainError;
pub(crate) use library::{Library, SongId};
