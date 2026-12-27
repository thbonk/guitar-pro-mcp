//
//   format.rs
//   guitar_pro_mcp::storage::format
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

//! The song formats, their versions and their file extensions.

use std::fmt;
use std::path::Path;

/// A song format without its exact version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FileKind {
    Gp3,
    Gp4,
    Gp5,
    Gpx,
    Gp,
    MuseScore,
    MusicXml,
    ScoreJson,
}

/// Versions of Guitar Pro 4 files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Gp4Version {
    V4_00,
    V4_06,
}

/// Versions of Guitar Pro 5 files. Version 5.2 writes files that call themselves 5.10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Gp5Version {
    V5_00,
    V5_10,
}

/// A song format with its exact version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FileFormat {
    Gp3,
    Gp4(Gp4Version),
    Gp5(Gp5Version),
    Gpx,
    Gp,
    MuseScore,
    MusicXml,
    ScoreJson,
}

impl FileKind {
    pub(crate) const ALL: [Self; 8] = [
        Self::Gp3,
        Self::Gp4,
        Self::Gp5,
        Self::Gpx,
        Self::Gp,
        Self::MuseScore,
        Self::MusicXml,
        Self::ScoreJson,
    ];

    /// The extensions of this format in lower case, the usual one first.
    pub(crate) fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Gp3 => &["gp3"],
            Self::Gp4 => &["gp4"],
            Self::Gp5 => &["gp5"],
            Self::Gpx => &["gpx"],
            Self::Gp => &["gp"],
            Self::MuseScore => &["mscz"],
            Self::MusicXml => &["musicxml", "xml"],
            Self::ScoreJson => &["score", "msor"],
        }
    }

    /// The format that belongs to the extension of `path`, in upper or lower case.
    pub(crate) fn from_extension(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_lowercase();
        Self::ALL
            .into_iter()
            .find(|kind| kind.extensions().contains(&extension.as_str()))
    }

    /// The format with the newest version that can be written.
    pub(crate) fn newest(self) -> FileFormat {
        match self {
            Self::Gp3 => FileFormat::Gp3,
            Self::Gp4 => FileFormat::Gp4(Gp4Version::V4_06),
            Self::Gp5 => FileFormat::Gp5(Gp5Version::V5_10),
            Self::Gpx => FileFormat::Gpx,
            Self::Gp => FileFormat::Gp,
            Self::MuseScore => FileFormat::MuseScore,
            Self::MusicXml => FileFormat::MusicXml,
            Self::ScoreJson => FileFormat::ScoreJson,
        }
    }
}

impl FileFormat {
    pub(crate) fn kind(self) -> FileKind {
        match self {
            Self::Gp3 => FileKind::Gp3,
            Self::Gp4(_) => FileKind::Gp4,
            Self::Gp5(_) => FileKind::Gp5,
            Self::Gpx => FileKind::Gpx,
            Self::Gp => FileKind::Gp,
            Self::MuseScore => FileKind::MuseScore,
            Self::MusicXml => FileKind::MusicXml,
            Self::ScoreJson => FileKind::ScoreJson,
        }
    }
}

/// All extensions the server can write, for messages.
pub(crate) fn extension_list() -> String {
    let extensions = FileKind::ALL.iter().flat_map(|kind| kind.extensions());
    extensions
        .map(|extension| format!(".{extension}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Name for people, such as "Guitar Pro 5".
impl fmt::Display for FileKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Gp3 => "Guitar Pro 3",
            Self::Gp4 => "Guitar Pro 4",
            Self::Gp5 => "Guitar Pro 5",
            Self::Gpx => "Guitar Pro 6",
            Self::Gp => "Guitar Pro 7 or later",
            Self::MuseScore => "MuseScore",
            Self::MusicXml => "MusicXML",
            Self::ScoreJson => "score JSON",
        })
    }
}

/// Name for people with the version, such as "Guitar Pro 5.10".
impl fmt::Display for FileFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gp4(Gp4Version::V4_00) => formatter.write_str("Guitar Pro 4.00"),
            Self::Gp4(Gp4Version::V4_06) => formatter.write_str("Guitar Pro 4.06"),
            Self::Gp5(Gp5Version::V5_00) => formatter.write_str("Guitar Pro 5.00"),
            Self::Gp5(Gp5Version::V5_10) => formatter.write_str("Guitar Pro 5.10"),
            Self::Gp3
            | Self::Gpx
            | Self::Gp
            | Self::MuseScore
            | Self::MusicXml
            | Self::ScoreJson => self.kind().fmt(formatter),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_extensions_to_formats() {
        let kind = |name: &str| FileKind::from_extension(Path::new(name));
        assert_eq!(kind("a.gp3"), Some(FileKind::Gp3));
        assert_eq!(kind("a.gp4"), Some(FileKind::Gp4));
        assert_eq!(kind("dir.gp3/A.GP5"), Some(FileKind::Gp5));
        assert_eq!(kind("a.gpx"), Some(FileKind::Gpx));
        assert_eq!(kind("a.gp"), Some(FileKind::Gp));
        assert_eq!(kind("a.mscz"), Some(FileKind::MuseScore));
        assert_eq!(kind("a.musicxml"), Some(FileKind::MusicXml));
        assert_eq!(kind("a.xml"), Some(FileKind::MusicXml));
        assert_eq!(kind("a.score"), Some(FileKind::ScoreJson));
        assert_eq!(kind("a.msor"), Some(FileKind::ScoreJson));
        for unknown in ["a.pdf", "a", "a.mxl", ".gp5", "a.gp5.bak"] {
            assert_eq!(kind(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn every_extension_leads_back_to_its_format() {
        for kind in FileKind::ALL {
            for extension in kind.extensions() {
                assert_eq!(
                    FileKind::from_extension(Path::new(&format!("a.{extension}"))),
                    Some(kind)
                );
                assert!(extension_list().contains(&format!(".{extension}")));
            }
            assert_eq!(kind.newest().kind(), kind);
        }
    }

    #[test]
    fn names_formats_with_their_version() {
        assert_eq!(
            FileFormat::Gp5(Gp5Version::V5_00).to_string(),
            "Guitar Pro 5.00"
        );
        assert_eq!(
            FileFormat::Gp4(Gp4Version::V4_06).to_string(),
            "Guitar Pro 4.06"
        );
        assert_eq!(FileKind::Gp5.to_string(), "Guitar Pro 5");
        assert_eq!(FileFormat::Gp.to_string(), "Guitar Pro 7 or later");
    }
}
