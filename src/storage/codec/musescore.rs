//
//   musescore.rs
//   guitar_pro_mcp::storage::codec::musescore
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

//! MuseScore 4 files.

use guitarpro::convert::legacy::loaded_score_to_legacy_song_with_losses;
use guitarpro::convert::loss::LossReport;
use guitarpro::convert::mscz::{loaded_score_to_mscx, mscx_to_loaded_score};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::{Song, read_mscz_bytes};

use super::super::CodecError;
use super::super::archive::{ArchiveEntry, pack};
use super::super::format::FileKind;

const CONTAINER: &str = "META-INF/container.xml";
const THUMBNAIL: &str = "Thumbnails/thumbnail.png";
const SCORE: &str = "score.mscx";
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container>
  <rootfiles>
    <rootfile full-path="score.mscx"/>
  </rootfiles>
</container>
"#;

/// Reads a MuseScore file whose content has been checked for its size.
///
/// # Errors
///
/// Fails if the file is damaged.
pub(super) fn decode(
    bytes: &[u8],
    mut entries: Vec<ArchiveEntry>,
) -> Result<(Song, Vec<ArchiveEntry>, LossReport), CodecError> {
    let file = read_mscz_bytes(bytes).map_err(|error| CodecError::Damaged {
        format: FileKind::MuseScore,
        reason: error.to_string(),
    })?;
    let score_name = file.archive.mscx_entry().map(|entry| entry.path.as_str());
    entries.retain(|entry| {
        Some(entry.name.as_str()) != score_name
            && entry.name != CONTAINER
            && entry.name != THUMBNAIL
    });
    let outcome = mscx_to_loaded_score(&file.mscx);
    let (song, mut losses) = loaded_score_to_legacy_song_with_losses(&outcome.score);
    for (name, count) in outcome.report.iter() {
        losses.note_n(name, usize::try_from(count).unwrap_or(usize::MAX));
    }
    Ok((song, entries, losses))
}

/// Writes a MuseScore file with container and score, followed by `entries`.
///
/// # Errors
///
/// Fails if the archive cannot be built.
pub(super) fn encode(song: &Song, entries: &[ArchiveEntry]) -> Result<Vec<u8>, CodecError> {
    let mscx = loaded_score_to_mscx(&legacy_song_to_loaded_score(song));
    let mut all = vec![
        ArchiveEntry::new(CONTAINER, MANIFEST.as_bytes()),
        ArchiveEntry::new(SCORE, mscx.raw_xml.into_bytes()),
    ];
    all.extend(entries.iter().cloned());
    pack(&all)
}

#[cfg(test)]
mod tests {
    use super::super::super::format::FileFormat;
    use super::super::decode;
    use super::*;

    const OTHER_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container><rootfiles><rootfile full-path="mein lied.mscx"/></rootfiles></container>"#;

    /// One guitar part with one measure: a quarter note on string 2 at fret 1, then a rest. The
    /// second part has no staff, which the crate reports as lost.
    const MSCX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.20"><Score><Division>480</Division>
<metaTag name="workTitle">Mein Lied</metaTag><metaTag name="composer">Ada</metaTag>
<Part id="1"><Staff id="1"><StaffType group="tablature"><name>tab6StrCommon</name></StaffType></Staff>
<trackName>Gitarre</trackName><Instrument id="guitar-steel"><longName>Gitarre</longName>
<StringData><frets>19</frets><string>40</string><string>45</string><string>50</string><string>55</string><string>59</string><string>64</string></StringData>
<Channel><program value="25"/></Channel></Instrument></Part>
<Part id="2"><trackName>Leer</trackName><Instrument id="flute"><longName>Leer</longName></Instrument></Part>
<Staff id="1"><Measure><voice><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
<Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc><fret>1</fret><string>1</string></Note></Chord>
<Rest><durationType>quarter</durationType></Rest><Rest><durationType>half</durationType></Rest></voice></Measure></Staff>
</Score></museScore>"#;

    fn file() -> Vec<u8> {
        pack(&[
            ArchiveEntry::new("score_style.mss", b"<museScore/>".as_slice()),
            ArchiveEntry::new("mein lied.mscx", MSCX.as_bytes()),
            ArchiveEntry::new(CONTAINER, OTHER_MANIFEST.as_bytes()),
            ArchiveEntry::new("Thumbnails/thumbnail.png", b"png".as_slice()),
            ArchiveEntry::new("viewsettings.json", b"{}".as_slice()),
        ])
        .unwrap()
    }

    #[test]
    fn reads_score_and_other_files() {
        let decoded = decode(&file()).unwrap();
        assert_eq!(decoded.format, FileFormat::MuseScore);
        assert_eq!(decoded.song.name, "Mein Lied");
        assert_eq!(decoded.song.tracks[0].name, "Gitarre");
        assert_eq!(decoded.song.tracks[0].strings.len(), 6);
        assert_eq!(super::super::tests::played(&decoded.song, 0), [[1]]);
        let names = decoded.entries.iter().map(|entry| entry.name.as_str());
        assert_eq!(
            names.collect::<Vec<_>>(),
            ["score_style.mss", "viewsettings.json"],
            "the picture of the old score is of no use after a change"
        );
    }

    #[test]
    fn reports_elements_it_cannot_convert() {
        let losses = decode(&file()).unwrap().losses;
        assert_eq!(
            losses.get("Part (without a staff of music)"),
            1,
            "{losses:?}"
        );
    }
}
