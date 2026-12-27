//
//   mod.rs
//   guitar_pro_mcp::storage::codec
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

//! Converts between the bytes of a file and the crate's `Song`.
//!
//! The songs are as the crate reads and writes them. In particular, the order of the strings
//! depends on the format; the domain layer brings songs into one form.

mod musescore;
mod musicxml;
mod score_json;

use guitarpro::convert::loss::LossReport;
use guitarpro::{GpError, Song};

use super::CodecError;
use super::archive::{ArchiveEntry, MAX_UNPACKED_BYTES, check_gpx_size, pack, unpack};
use super::detect::detect;
use super::format::{FileFormat, Gp4Version, Gp5Version};

/// The score in a `.gp` archive.
const GP_SCORE: &str = "Content/score.gpif";
/// The entry that Guitar Pro puts into every `.gp` archive.
const GP_VERSION: &str = "VERSION";

/// The content of a file.
#[derive(Debug)]
pub(crate) struct Decoded {
    pub(crate) song: Song,
    pub(crate) format: FileFormat,
    /// The files in the archive other than the score.
    pub(crate) entries: Vec<ArchiveEntry>,
    /// What the crate found in the file, but could not take over.
    pub(crate) losses: LossReport,
}

/// A song as the content of a file.
#[derive(Debug)]
pub(crate) struct Encoded {
    pub(crate) bytes: Vec<u8>,
    /// What the crate knows it left out. This is not complete.
    pub(crate) losses: LossReport,
}

/// Reads a song in any supported format, which is recognised by the content.
///
/// The crate may panic on damaged files, so this must run where a panic can be caught.
///
/// # Errors
///
/// Fails if the format is not supported, or the file is damaged or unpacks to too much content.
pub(crate) fn decode(bytes: &[u8]) -> Result<Decoded, CodecError> {
    let format = detect(bytes)?;
    let kind = format.kind();
    let damaged = |error: GpError| CodecError::Damaged {
        format: kind,
        reason: error.to_string(),
    };
    let mut song = Song::default();
    let mut entries = Vec::new();
    let mut losses = LossReport::new();
    match format {
        FileFormat::Gp3 => song.read_gp3(bytes).map_err(damaged)?,
        FileFormat::Gp4(_) => song.read_gp4(bytes).map_err(damaged)?,
        FileFormat::Gp5(_) => song.read_gp5(bytes).map_err(damaged)?,
        FileFormat::Gpx => {
            check_gpx_size(bytes, MAX_UNPACKED_BYTES)?;
            song.read_gpx(bytes).map_err(damaged)?;
        }
        FileFormat::Gp => {
            entries = unpack(bytes, kind, MAX_UNPACKED_BYTES)?;
            entries.retain(|entry| entry.name != GP_SCORE);
            song.read_gp(bytes).map_err(damaged)?;
            song.backing_track_audio = None;
        }
        FileFormat::MuseScore => {
            let unpacked = unpack(bytes, kind, MAX_UNPACKED_BYTES)?;
            (song, entries, losses) = musescore::decode(bytes, unpacked)?;
        }
        FileFormat::MusicXml => (song, losses) = musicxml::decode(bytes)?,
        FileFormat::ScoreJson => (song, losses) = score_json::decode(bytes)?,
    }
    Ok(Decoded {
        song,
        format,
        entries,
        losses,
    })
}

/// Writes a song. `entries` are added to the archive of formats that have one.
///
/// # Errors
///
/// Fails if the format cannot hold the song.
pub(crate) fn encode(
    song: &Song,
    format: FileFormat,
    entries: &[ArchiveEntry],
) -> Result<Encoded, CodecError> {
    let kind = format.kind();
    let failed = |reason: String| CodecError::Encode {
        format: kind,
        reason,
    };
    let measures = song.measure_headers.len();
    // The crate's writers index into these lists and would panic.
    if song.tracks.is_empty() || measures == 0 {
        return Err(failed("it has no tracks or no measures".to_owned()));
    }
    if song
        .tracks
        .iter()
        .any(|track| track.measures.len() != measures)
    {
        return Err(failed("its tracks differ in length".to_owned()));
    }
    let legacy = |version| -> Result<Encoded, CodecError> {
        Ok(Encoded {
            bytes: song
                .write(version, None)
                .map_err(|error| failed(error.to_string()))?,
            losses: song.write_losses(version),
        })
    };
    let bytes = match format {
        FileFormat::Gp3 => return legacy((3, 0, 0)),
        FileFormat::Gp4(Gp4Version::V4_00) => return legacy((4, 0, 0)),
        FileFormat::Gp4(Gp4Version::V4_06) => return legacy((4, 0, 6)),
        FileFormat::Gp5(Gp5Version::V5_00) => return legacy((5, 0, 0)),
        FileFormat::Gp5(Gp5Version::V5_10) => return legacy((5, 1, 0)),
        FileFormat::Gpx => song
            .write_gpx()
            .map_err(|error| failed(error.to_string()))?,
        FileFormat::Gp => {
            let score = song.write_gp().map_err(|error| failed(error.to_string()))?;
            let mut all = unpack(&score, kind, u64::MAX)?;
            all.extend(entries.iter().cloned());
            if !all.iter().any(|entry| entry.name == GP_VERSION) {
                all.push(ArchiveEntry::new(GP_VERSION, b"7.0".as_slice()));
            }
            pack(&all)?
        }
        FileFormat::MuseScore => musescore::encode(song, entries)?,
        FileFormat::MusicXml => musicxml::encode(song)?,
        FileFormat::ScoreJson => score_json::encode(song)?,
    };
    Ok(Encoded {
        bytes,
        losses: LossReport::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::archive;
    use super::super::format::{FileKind, Gp4Version, Gp5Version};
    use super::*;
    use crate::test_songs;

    /// All formats, with every version of them.
    pub(super) const FORMATS: [FileFormat; 10] = [
        FileFormat::Gp3,
        FileFormat::Gp4(Gp4Version::V4_00),
        FileFormat::Gp4(Gp4Version::V4_06),
        FileFormat::Gp5(Gp5Version::V5_00),
        FileFormat::Gp5(Gp5Version::V5_10),
        FileFormat::Gpx,
        FileFormat::Gp,
        FileFormat::MuseScore,
        FileFormat::MusicXml,
        FileFormat::ScoreJson,
    ];

    /// The frets of a track, per beat with notes.
    pub(super) fn played(song: &Song, track: usize) -> Vec<Vec<i16>> {
        let measures = song.tracks[track].measures.iter();
        measures
            .flat_map(|measure| &measure.voices)
            .flat_map(|voice| &voice.beats)
            .filter(|beat| !beat.notes.is_empty())
            .map(|beat| {
                let mut frets: Vec<_> = beat.notes.iter().map(|note| note.value).collect();
                frets.sort_unstable();
                frets
            })
            .collect()
    }

    #[test]
    fn keeps_a_song_in_every_format() {
        let song = test_songs::band();
        for format in FORMATS {
            let encoded = encode(&song, format, &[]).unwrap();
            let decoded = decode(&encoded.bytes).unwrap();
            assert_eq!(decoded.format, format);
            assert_eq!(decoded.song.name, "Band", "{format}");
            assert_eq!(decoded.song.tempo, 120, "{format}");
            assert_eq!(decoded.song.measure_headers.len(), 8, "{format}");
            let numerators = decoded.song.measure_headers.iter();
            assert_eq!(
                numerators
                    .map(|header| header.time_signature.numerator)
                    .collect::<Vec<_>>(),
                [4, 4, 4, 4, 3, 3, 3, 3],
                "{format}"
            );
            for track in 0..3 {
                assert_eq!(
                    decoded.song.tracks[track].name, song.tracks[track].name,
                    "{format}"
                );
                assert_eq!(
                    played(&decoded.song, track),
                    played(&song, track),
                    "{format}, track {track}"
                );
            }
        }
    }

    #[test]
    fn refuses_a_song_without_tracks_or_with_missing_measures() {
        let mut song = test_songs::band();
        song.tracks[1].measures.pop();
        for format in FORMATS {
            assert!(
                matches!(encode(&song, format, &[]), Err(CodecError::Encode { .. })),
                "{format}"
            );
        }
        song.tracks.clear();
        for format in FORMATS {
            assert!(encode(&song, format, &[]).is_err(), "{format}");
        }
    }

    #[test]
    fn reports_what_guitar_pro_3_cannot_hold() {
        let mut song = test_songs::band();
        song.tracks[0].measures[0].voices.push(guitarpro::Voice {
            beats: vec![test_songs::frets(1, &[(6, 0)])],
            ..guitarpro::Voice::default()
        });
        let losses = encode(&song, FileFormat::Gp3, &[]).unwrap().losses;
        assert!(!losses.is_empty());
        let same = encode(&song, FileFormat::Gp5(Gp5Version::V5_10), &[]).unwrap();
        assert!(same.losses.is_empty(), "{:?}", same.losses);
    }

    #[test]
    fn separates_the_other_files_of_a_gp_archive() {
        let song = test_songs::band();
        let entries = [
            ArchiveEntry::new("Content/Preferences.json", b"{}".as_slice()),
            ArchiveEntry::new("VERSION", b"7.0".as_slice()),
            ArchiveEntry::new("Content/Assets/take.mp3", b"ID3 sound".as_slice()),
        ];
        let bytes = encode(&song, FileFormat::Gp, &entries).unwrap().bytes;
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.entries, entries);
        assert!(
            decoded.song.backing_track_audio.is_none(),
            "the sound is only in the entries, so that edits do not copy it"
        );
    }

    #[test]
    fn writes_the_version_entry_of_gp_files() {
        let bytes = encode(&test_songs::band(), FileFormat::Gp, &[])
            .unwrap()
            .bytes;
        let entries = archive::unpack(&bytes, FileKind::Gp, 1 << 20).unwrap();
        let names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["Content/score.gpif", "VERSION"]);
        assert_eq!(&*entries[1].bytes, b"7.0");
    }

    #[test]
    fn keeps_the_entries_of_musescore_files() {
        let song = test_songs::band();
        let entries = [
            ArchiveEntry::new("score_style.mss", b"<museScore/>".as_slice()),
            ArchiveEntry::new("Pictures/a.png", b"picture".as_slice()),
        ];
        let bytes = encode(&song, FileFormat::MuseScore, &entries)
            .unwrap()
            .bytes;
        assert_eq!(decode(&bytes).unwrap().entries, entries);
    }

    #[test]
    fn rejects_damaged_files() {
        for format in FORMATS {
            // These readers accept a file that ends early or panic; the caller handles both.
            let whole = encode(&test_songs::band(), format, &[]).unwrap().bytes;
            if matches!(format, FileFormat::Gpx) {
                continue;
            }
            for length in [30, whole.len() / 2] {
                let result = decode(&whole[..length]);
                assert!(result.is_err(), "{format} cut to {length}");
            }
        }
    }

    #[test]
    fn refuses_files_that_unpack_to_too_much() {
        let mut bytes = b"BCFZ".to_vec();
        bytes.extend((200u32 << 20).to_le_bytes());
        bytes.extend([0; 100]);
        let error = decode(&bytes).unwrap_err().to_string();
        assert_eq!(error, "the content takes more than 128 MB unpacked");
    }
}
