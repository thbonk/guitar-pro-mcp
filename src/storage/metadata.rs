//
//   metadata.rs
//   guitar_pro_mcp::storage::metadata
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

//! Changes the metadata of a song file without touching anything else in it.

use std::collections::BTreeMap;

use guitarpro::io::metadata_patch::{
    MetadataError, MetadataField, MetadataValues, PatchFormat, patch_metadata, read_metadata,
};

use super::CodecError;
use super::archive::{MAX_UNPACKED_BYTES, check_gpx_size, unpack};
use super::detect::detect;
use super::format::FileKind;

/// Texts by the name of their field.
pub(crate) type Metadata = BTreeMap<&'static str, String>;

/// Sets metadata in the content of a song file. Returns the new content and the values of the given
/// fields before and after the change. May panic on damaged files.
///
/// # Errors
///
/// Fails if the format cannot store a field or a text, or if the file cannot be read.
pub(crate) fn change_metadata(
    bytes: &[u8],
    changes: &Metadata,
) -> Result<(Vec<u8>, Metadata, Metadata), CodecError> {
    let kind = detect(bytes)?.kind();
    let format = match kind {
        FileKind::Gp3 => PatchFormat::Gp3,
        FileKind::Gp4 => PatchFormat::Gp4,
        FileKind::Gp5 => PatchFormat::Gp5,
        FileKind::Gpx => PatchFormat::Gpx,
        FileKind::Gp => PatchFormat::Gp,
        FileKind::MuseScore => PatchFormat::Mscz,
        FileKind::MusicXml | FileKind::ScoreJson => {
            return Err(CodecError::Metadata {
                reason: format!("{kind} files can only be changed as open songs"),
            });
        }
    };
    match kind {
        FileKind::Gpx => check_gpx_size(bytes, MAX_UNPACKED_BYTES)?,
        FileKind::Gp | FileKind::MuseScore => {
            unpack(bytes, kind, MAX_UNPACKED_BYTES)?;
        }
        _ => {}
    }
    let mut values = MetadataValues::new();
    for (&name, text) in changes {
        let field = format.supported_fields().iter();
        let field = field.copied().find(|field| field_name(*field) == name);
        let field = field.ok_or_else(|| {
            let fields = format.supported_fields().iter();
            let fields: Vec<_> = fields.map(|field| field_name(*field)).collect();
            CodecError::Metadata {
                reason: format!(
                    "{kind} files have no field {name}; their fields are {}",
                    fields.join(", ")
                ),
            }
        })?;
        values.insert(field, text.clone());
    }
    let failed = |error: MetadataError| match error {
        MetadataError::Malformed { detail, .. } => CodecError::Damaged {
            format: kind,
            reason: detail,
        },
        other => CodecError::Metadata {
            reason: other.to_string(),
        },
    };
    let read = |bytes: &[u8]| -> Result<Metadata, CodecError> {
        let mut found = read_metadata(format, bytes).map_err(failed)?;
        let fields = values.keys();
        Ok(fields
            .map(|field| (field_name(*field), found.remove(field).unwrap_or_default()))
            .collect())
    };
    let old = read(bytes)?;
    let changed = patch_metadata(format, bytes, &values).map_err(failed)?;
    let new = read(&changed)?;
    Ok((changed, old, new))
}

/// The name of a field in the tools.
fn field_name(field: MetadataField) -> &'static str {
    match field {
        MetadataField::Tabber => "transcriber",
        MetadataField::Notice => "notices",
        other => other.name(),
    }
}
