//
//   adapt.rs
//   guitar_pro_mcp::domain::adapt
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

//! Moves content to where the target format stores it.

use guitarpro::edit::lyrics::song_lyrics_from_track;
use guitarpro::model::legacy::mix_table::{MixTableChange, MixTableItem};
use guitarpro::{BeatStatus, Song};

use super::normal::{restore, reverse_strings};
use super::{graces, similes};
use crate::storage::FileKind;

/// A copy of a song in normal form that the writer for `format` stores completely, as far as the
/// format allows.
pub(super) fn adapt(song: &Song, format: FileKind) -> Song {
    let mut song = song.clone();
    if !has_simile_marks(format) {
        for track in &mut song.tracks {
            similes::expand(track);
        }
    }
    match format {
        FileKind::Gp3 | FileKind::Gp4 | FileKind::Gp5 => {
            graces::to_notes(&mut song);
            tempo_changes_to_beats(&mut song);
            let sung = song
                .tracks
                .iter()
                .position(|track| !track.lyrics.is_empty());
            if let Some(track) = sung {
                // Only fails for a track that does not exist or has a number above 255.
                let _ = song_lyrics_from_track(&mut song, track);
            }
        }
        FileKind::Gp | FileKind::Gpx => {
            graces::to_beats(&mut song);
            song.tracks.iter_mut().for_each(reverse_strings);
        }
        FileKind::MuseScore | FileKind::MusicXml | FileKind::ScoreJson => {}
    }
    if let Some(first) = song.measure_headers.first() {
        song.key = first.key_signature.clone();
    }
    restore(&mut song);
    song
}

/// Puts the tempo changes of measures on the first beat that exists, in the first track if
/// possible.
fn tempo_changes_to_beats(song: &mut Song) {
    for (bar, header) in song.measure_headers.iter().enumerate() {
        if header.tempo <= 0 {
            continue;
        }
        let measures = song
            .tracks
            .iter_mut()
            .filter_map(|track| track.measures.get_mut(bar));
        let mut beats = measures
            .filter_map(|measure| measure.voices.first_mut()?.beats.first_mut())
            .filter(|beat| beat.status != BeatStatus::Empty);
        if let Some(beat) = beats.next() {
            let change = beat
                .effect
                .mix_table_change
                .get_or_insert_with(MixTableChange::default);
            change.hide_tempo = false;
            change.tempo = Some(MixTableItem {
                value: u8::try_from(header.tempo).unwrap_or(u8::MAX),
                all_tracks: true,
                ..MixTableItem::default()
            });
        }
    }
}

/// Whether the format has simile marks.
pub(super) fn has_simile_marks(format: FileKind) -> bool {
    matches!(format, FileKind::Gp | FileKind::Gpx | FileKind::ScoreJson)
}

#[cfg(test)]
mod tests {
    use guitarpro::model::legacy::effects::GraceEffect;

    use super::*;
    use crate::domain::Document;
    use crate::domain::music::read_headers;
    use crate::storage::{FileFormat, encode};
    use crate::test_songs;

    /// Writes the song as `format` and reads it back.
    fn convert(song: &Song, format: FileFormat) -> Song {
        let bytes = encode(&adapt(song, format.kind()), format, &[])
            .unwrap()
            .bytes;
        Document::read("test", &bytes).unwrap().0.song
    }

    fn debug<T: std::fmt::Debug>(value: &T) -> String {
        format!("{value:?}")
    }

    #[test]
    fn keeps_strings_and_frets() {
        let mut song = test_songs::band();
        song.tracks[1].strings = vec![(1, 62), (2, 59), (3, 55), (4, 50), (5, 67)]; // banjo
        for format in [FileKind::Gp5, FileKind::Gp, FileKind::Gpx, FileKind::Gp3] {
            let read = convert(&song, format.newest());
            for (track, expected) in read.tracks.iter().zip(&song.tracks).take(2) {
                assert_eq!(track.strings, expected.strings, "{format}");
                let notes = |track: &guitarpro::Track| -> Vec<(i8, i16)> {
                    let voices = track.measures.iter().map(|measure| &measure.voices[0]);
                    let notes = voices.flat_map(|voice| &voice.beats).flat_map(|beat| {
                        let mut notes: Vec<_> = beat
                            .notes
                            .iter()
                            .map(|note| (note.string, note.value))
                            .collect();
                        notes.sort_unstable();
                        notes
                    });
                    notes.collect()
                };
                assert_eq!(notes(track), notes(expected), "{format}");
            }
        }
    }

    #[test]
    fn keeps_tempo_changes() {
        let song = test_songs::tempo_changes();
        for format in [
            FileKind::Gp3,
            FileKind::Gp4,
            FileKind::Gp5,
            FileKind::Gp,
            FileKind::Gpx,
        ] {
            let read = convert(&song, format.newest());
            assert_eq!(
                debug(&read_headers(&read)),
                debug(&read_headers(&song)),
                "{format}"
            );
        }
    }

    #[test]
    fn keeps_syllables_on_their_beats() {
        let song = test_songs::lyrics();
        let syllables = |song: &Song| -> Vec<String> {
            let measures = song.tracks[0].measures.iter();
            let beats = measures.flat_map(|measure| &measure.voices[0].beats);
            beats
                .map(|beat| beat.lyrics.first().cloned().unwrap_or_default())
                .collect()
        };
        for format in [FileKind::Gp4, FileKind::Gp5, FileKind::Gp, FileKind::Gpx] {
            assert_eq!(
                syllables(&convert(&song, format.newest())),
                syllables(&song),
                "{format}"
            );
        }
    }

    #[test]
    fn keeps_grace_notes() {
        let mut song = test_songs::band();
        let note = &mut song.tracks[0].measures[0].voices[0].beats[1].notes[0];
        note.effect.grace = Some(GraceEffect {
            duration: 32,
            fret: 5,
            ..GraceEffect::default()
        });
        let as_gp = convert(&song, FileFormat::Gp);
        let beats = &as_gp.tracks[0].measures[0].voices[0].beats;
        assert_eq!(beats.len(), 5);
        assert_eq!((beats[1].notes[0].string, beats[1].notes[0].value), (2, 5));
        let as_gp5 = convert(&as_gp, FileKind::Gp5.newest());
        let beats = &as_gp5.tracks[0].measures[0].voices[0].beats;
        assert_eq!(beats.len(), 4);
        let note = beats[1].notes.iter().find(|note| note.string == 2).unwrap();
        assert_eq!(note.effect.grace.as_ref().unwrap().fret, 5);
    }

    #[test]
    fn writes_out_simile_marks_where_there_are_none() {
        let song = test_songs::simile_marks();
        let as_gp5 = convert(&song, FileKind::Gp5.newest());
        assert_eq!(as_gp5.tracks[0].measures[6].voices[0].beats.len(), 4);
        let as_gp = convert(&song, FileFormat::Gp);
        assert_eq!(
            as_gp.tracks[0].measures[6].simile_mark.as_deref(),
            Some("SecondOfDouble")
        );
    }
}
