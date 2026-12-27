//
//   detect.rs
//   guitar_pro_mcp::storage::detect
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

//! Recognises song formats by their content.

use std::io::Cursor;

use guitarpro::io::any::{ScoreFormat, detect_format};
use quick_xml::events::Event;

use super::format::{FileFormat, Gp4Version, Gp5Version};

/// A file the server cannot open.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Unsupported {
    #[error("this is compressed MusicXML (.mxl), which the server cannot read")]
    CompressedMusicXml,
    #[error("this is clipboard data of Guitar Pro, not a song file")]
    Clipboard,
    #[error("this is a file of Guitar Pro {version}, which the server cannot read")]
    OldGuitarPro { version: String },
    #[error("this is not a song file that the server knows")]
    Unknown,
}

/// The format of a file with this content.
///
/// # Errors
///
/// Fails if the content is not a song the server can read.
pub(crate) fn detect(bytes: &[u8]) -> Result<FileFormat, Unsupported> {
    if let Some(result) = detect_legacy(bytes) {
        return result;
    }
    match detect_format(bytes) {
        Some(ScoreFormat::Gpx) => Ok(FileFormat::Gpx),
        Some(ScoreFormat::Gp | ScoreFormat::Mscz) => detect_archive(bytes),
        // Older formats have been handled above, with their exact version.
        Some(ScoreFormat::Gp3 | ScoreFormat::Gp4 | ScoreFormat::Gp5) => Err(Unsupported::Unknown),
        None => detect_text(bytes),
    }
}

/// Recognises files that start with a version text: Guitar Pro 5 and older, and clipboard data.
fn detect_legacy(bytes: &[u8]) -> Option<Result<FileFormat, Unsupported>> {
    let length = usize::from(*bytes.first()?);
    let text = std::str::from_utf8(bytes.get(1..=length)?).ok()?;
    if text.starts_with("CLIPBOARD G") {
        return Some(Err(Unsupported::Clipboard));
    }
    let version = text
        .strip_prefix("FICHIER GUITAR PRO v")
        .or_else(|| text.strip_prefix("FICHIER GUITARE PRO v"))?;
    let (major, minor) = version.split_once('.')?;
    Some(match (major, minor) {
        ("1" | "2", _) => Err(Unsupported::OldGuitarPro {
            version: version.to_owned(),
        }),
        ("3", _) => Ok(FileFormat::Gp3),
        ("4", "00") => Ok(FileFormat::Gp4(Gp4Version::V4_00)),
        ("4", _) => Ok(FileFormat::Gp4(Gp4Version::V4_06)),
        ("5", "00") => Ok(FileFormat::Gp5(Gp5Version::V5_00)),
        ("5", _) => Ok(FileFormat::Gp5(Gp5Version::V5_10)),
        _ => Err(Unsupported::Unknown),
    })
}

/// Tells the ZIP archives apart by the files in them.
fn detect_archive(bytes: &[u8]) -> Result<FileFormat, Unsupported> {
    let archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Unsupported::Unknown)?;
    let names: Vec<_> = archive.file_names().flatten().collect();
    if names.iter().any(|name| name == "Content/score.gpif") {
        Ok(FileFormat::Gp)
    } else if names.iter().any(|name| name.ends_with(".mscx")) {
        Ok(FileFormat::MuseScore)
    } else if names.iter().any(|name| name == "META-INF/container.xml") {
        Err(Unsupported::CompressedMusicXml)
    } else {
        Err(Unsupported::Unknown)
    }
}

/// Recognises MusicXML by its root element and score JSON by its first character.
fn detect_text(bytes: &[u8]) -> Result<FileFormat, Unsupported> {
    let text = std::str::from_utf8(bytes).map_err(|_| Unsupported::Unknown)?;
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with('{') {
        return Ok(FileFormat::ScoreJson);
    }
    if !text.starts_with('<') {
        return Err(Unsupported::Unknown);
    }
    let mut reader = quick_xml::Reader::from_str(text);
    loop {
        match reader.read_event() {
            Ok(Event::Start(root) | Event::Empty(root)) => {
                return match root.name().as_ref() {
                    "score-partwise" | "score-timewise" => Ok(FileFormat::MusicXml),
                    _ => Err(Unsupported::Unknown),
                };
            }
            Ok(Event::Eof) | Err(_) => return Err(Unsupported::Unknown),
            Ok(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::archive::{ArchiveEntry, pack};
    use super::super::format::{Gp4Version, Gp5Version};
    use super::*;
    use crate::test_songs;

    fn legacy_header(text: &str) -> Vec<u8> {
        let mut bytes = vec![text.len() as u8];
        bytes.extend(text.as_bytes());
        bytes.resize(200, 0);
        bytes
    }

    fn zip(names: &[&str]) -> Vec<u8> {
        let entries: Vec<_> = names
            .iter()
            .map(|name| ArchiveEntry::new(*name, b"content".as_slice()))
            .collect();
        pack(&entries).unwrap()
    }

    #[test]
    fn recognises_guitar_pro_with_its_exact_version() {
        let song = test_songs::band();
        for (version, format) in [
            ((3, 0, 0), FileFormat::Gp3),
            ((4, 0, 0), FileFormat::Gp4(Gp4Version::V4_00)),
            ((4, 0, 6), FileFormat::Gp4(Gp4Version::V4_06)),
            ((5, 0, 0), FileFormat::Gp5(Gp5Version::V5_00)),
            ((5, 1, 0), FileFormat::Gp5(Gp5Version::V5_10)),
        ] {
            assert_eq!(detect(&song.write(version, None).unwrap()), Ok(format));
        }
        assert_eq!(detect(&song.write_gpx().unwrap()), Ok(FileFormat::Gpx));
        assert_eq!(detect(&song.write_gp().unwrap()), Ok(FileFormat::Gp));
    }

    #[test]
    fn recognises_the_other_formats() {
        let detected = |text: &str| detect(text.as_bytes());
        assert_eq!(
            detect(&zip(&["META-INF/container.xml", "song.mscx"])),
            Ok(FileFormat::MuseScore)
        );
        for text in [
            "<score-partwise version=\"4.0\">",
            "\u{feff}<?xml version=\"1.0\"?>\n<!-- <x> --><score-partwise/>",
            "<?xml version=\"1.0\"?><!DOCTYPE score-timewise PUBLIC \"a>\" \"b\"><score-timewise>",
        ] {
            assert_eq!(detected(text), Ok(FileFormat::MusicXml), "{text}");
        }
        assert_eq!(detected(" \n{\"metadata\":"), Ok(FileFormat::ScoreJson));
    }

    #[test]
    fn names_files_it_cannot_open() {
        assert_eq!(
            detect(&zip(&["META-INF/container.xml", "song.xml"])),
            Err(Unsupported::CompressedMusicXml)
        );
        for text in ["CLIPBOARD GP 5.2", "CLIPBOARD GUITAR PRO 4.0 [c6]"] {
            assert_eq!(detect(&legacy_header(text)), Err(Unsupported::Clipboard));
        }
        for (text, version) in [
            ("FICHIER GUITAR PRO v2.21", "2.21"),
            ("FICHIER GUITARE PRO v1.04", "1.04"),
        ] {
            let version = version.to_owned();
            assert_eq!(
                detect(&legacy_header(text)),
                Err(Unsupported::OldGuitarPro { version })
            );
        }
    }

    #[test]
    fn rejects_everything_else() {
        let photo = [0x89, b'P', b'N', b'G', 1, 2, 3, 4];
        for bytes in [
            b"".as_slice(),
            &photo,
            b"<html><body>",
            b"<?xml version=\"1.0\"?><project/>",
            b"hello",
            b"PK\x03\x04 damaged",
            &zip(&["word/document.xml"]),
            &legacy_header("FICHIER GUITAR PRO v9.00"),
        ] {
            assert_eq!(
                detect(bytes),
                Err(Unsupported::Unknown),
                "{:?}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(30)])
            );
        }
    }
}
