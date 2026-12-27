//
//   archive.rs
//   guitar_pro_mcp::storage::archive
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

//! ZIP archives, which `.gp` and `.mscz` files are, and the limit for unpacked content.

use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use super::CodecError;
use super::format::FileKind;

/// The most content a file may unpack to. Real song files need a fraction of it.
pub(crate) const MAX_UNPACKED_BYTES: u64 = 128 * 1024 * 1024;

/// A file inside a song archive. Cloning it does not copy the content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArchiveEntry {
    pub(crate) name: String,
    pub(crate) bytes: Arc<[u8]>,
}

impl ArchiveEntry {
    pub(crate) fn new(name: impl Into<String>, bytes: impl Into<Arc<[u8]>>) -> Self {
        Self {
            name: name.into(),
            bytes: bytes.into(),
        }
    }
}

/// Reads all files of an archive in their order.
///
/// # Errors
///
/// Fails if the archive is damaged or if its files have more than `limit` bytes together. The
/// sizes in the archive are not trusted, because they may be wrong.
pub(crate) fn unpack(
    bytes: &[u8],
    kind: FileKind,
    limit: u64,
) -> Result<Vec<ArchiveEntry>, CodecError> {
    let damaged = |error: &dyn std::fmt::Display| CodecError::Damaged {
        format: kind,
        reason: error.to_string(),
    };
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|error| damaged(&error))?;
    let mut entries = Vec::new();
    let mut left = limit;
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(|error| damaged(&error))?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().map_err(|error| damaged(&error))?.into_owned();
        let mut content = Vec::new();
        // One byte more than allowed shows that the limit is exceeded.
        let read = file
            .take(left.saturating_add(1))
            .read_to_end(&mut content)
            .map_err(|error| damaged(&error))?;
        left = left
            .checked_sub(read as u64)
            .ok_or(CodecError::TooMuchContent { limit })?;
        entries.push(ArchiveEntry::new(name, content));
    }
    Ok(entries)
}

/// Writes an archive. The same entries always give the same bytes.
///
/// # Errors
///
/// Fails if two entries have the same name.
pub(crate) fn pack(entries: &[ArchiveEntry]) -> Result<Vec<u8>, CodecError> {
    let failed = |error: &dyn std::fmt::Display| CodecError::Archive {
        reason: error.to_string(),
    };
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for entry in entries {
        writer
            .start_file(&entry.name, options)
            .map_err(|error| failed(&error))?;
        writer
            .write_all(&entry.bytes)
            .map_err(|error| failed(&error))?;
    }
    let cursor = writer.finish().map_err(|error| failed(&error))?;
    Ok(cursor.into_inner())
}

/// Checks the unpacked size of a `.gpx` file, which it states in its header.
///
/// # Errors
///
/// Fails if the size is above `limit` or if the header is incomplete.
pub(crate) fn check_gpx_size(bytes: &[u8], limit: u64) -> Result<(), CodecError> {
    if !bytes.starts_with(b"BCFZ") {
        return Ok(());
    }
    let size = bytes
        .get(4..8)
        .and_then(|size| <[u8; 4]>::try_from(size).ok())
        .ok_or_else(|| CodecError::Damaged {
            format: FileKind::Gpx,
            reason: "it ends within the header".to_owned(),
        })?;
    // A negative size becomes a huge one here.
    if u64::from(u32::from_le_bytes(size)) > limit {
        Err(CodecError::TooMuchContent { limit })
    } else {
        Ok(())
    }
}

/// The kind of a file that is neither sound nor picture.
pub(crate) const OTHER_FILE: &str = "other";

/// What an embedded file is, by its extension.
pub(crate) fn file_kind(name: &str) -> &'static str {
    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str());
    match extension.map(str::to_lowercase).as_deref() {
        Some("mp3" | "ogg" | "wav" | "flac" | "m4a" | "aac" | "aif" | "aiff") => "audio",
        Some("png" | "jpg" | "jpeg" | "svg" | "gif" | "bmp") => "image",
        _ => OTHER_FILE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_and_unpacks_in_order() {
        let entries = vec![
            ArchiveEntry::new("VERSION", b"7.0".as_slice()),
            ArchiveEntry::new("Content/score.gpif", vec![b'x'; 10_000]),
        ];
        let bytes = pack(&entries).unwrap();
        assert!(bytes.len() < 1000, "the content is compressed");
        assert_eq!(unpack(&bytes, FileKind::Gp, 10_003).unwrap(), entries);
        assert_eq!(pack(&entries).unwrap(), bytes, "no time stamps");
    }

    #[test]
    fn refuses_archives_that_unpack_to_more_than_the_limit() {
        let zeros = vec![0; 300_000];
        let entries = [
            ArchiveEntry::new("a", zeros.clone()),
            ArchiveEntry::new("b", zeros),
        ];
        let mut bytes = pack(&entries).unwrap();
        assert!(bytes.len() < 2000);
        let too_much = |bytes: &[u8]| {
            matches!(
                unpack(bytes, FileKind::Gp, 599_999),
                Err(CodecError::TooMuchContent { limit: 599_999 })
            )
        };
        assert!(too_much(&bytes));
        // An archive that claims a smaller size must not get through either.
        let claimed = 300_000u32.to_le_bytes();
        let places: Vec<_> = bytes
            .windows(4)
            .enumerate()
            .filter_map(|(at, window)| (window == claimed).then_some(at))
            .collect();
        assert_eq!(places.len(), 4, "one in each header");
        for at in places {
            bytes[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
        }
        assert!(unpack(&bytes, FileKind::Gp, 1000).is_err());
    }

    #[test]
    fn reports_damaged_archives() {
        let mut bytes = pack(&[ArchiveEntry::new("a", vec![7; 5000])]).unwrap();
        bytes.truncate(60);
        assert!(matches!(
            unpack(&bytes, FileKind::Gp, 10_000),
            Err(CodecError::Damaged {
                format: FileKind::Gp,
                ..
            })
        ));
    }

    #[test]
    fn checks_the_size_in_the_gpx_header() {
        let file = |size: i32| [b"BCFZ".as_slice(), &size.to_le_bytes(), b"rest"].concat();
        assert!(check_gpx_size(&file(1000), 1000).is_ok());
        for size in [1001, i32::MAX, -1] {
            assert!(
                matches!(
                    check_gpx_size(&file(size), 1000),
                    Err(CodecError::TooMuchContent { limit: 1000 })
                ),
                "{size}"
            );
        }
        assert!(
            check_gpx_size(b"BCFS and content", 1000).is_ok(),
            "not packed"
        );
        assert!(matches!(
            check_gpx_size(b"BCFZ\x01", 1000),
            Err(CodecError::Damaged { .. })
        ));
    }
}
