//
//   normal.rs
//   guitar_pro_mcp::domain::normal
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

//! Brings songs into the one form that all tools work with, wherever a song comes from.

use guitarpro::audio::midi::{DEFAULT_PERCUSSION_CHANNEL, MIDI_CHANNEL_COUNT, MidiChannel};
use guitarpro::edit::lyrics::to_track_lyrics;
use guitarpro::model::legacy::key_signature::Duration;
use guitarpro::model::legacy::lyric::Lyrics;
use guitarpro::model::legacy::mix_table::{MixTableChange, WahEffect};
use guitarpro::model::legacy::rse::RseInstrument;
use guitarpro::{Beat, BeatStatus, Measure, Song, TimeSignature, Track, Voice};

use super::music::DEFAULT_TRILL_SPEED;
use super::time::{QUARTER, beat_ticks, measure_ticks};
use crate::storage::FileKind;

/// Brings a song that was read from a file of this format into the normal form.
pub(crate) fn normalize(song: &mut Song, format: FileKind) {
    for track in &mut song.tracks {
        if is_lowest_first(track, format) {
            reverse_strings(track);
        }
    }
    match format {
        FileKind::Gp3 | FileKind::Gp4 | FileKind::Gp5 => {}
        FileKind::Gpx | FileKind::Gp => {
            mark_grace_beats(song);
            set_trill_speed(song);
        }
        // These converters may repeat the current tempo.
        FileKind::MuseScore | FileKind::MusicXml | FileKind::ScoreJson => {
            let mut current = i32::from(song.tempo);
            for header in &mut song.measure_headers {
                if header.tempo == current {
                    header.tempo = 0;
                } else if header.tempo > 0 {
                    current = header.tempo;
                }
            }
        }
    }
    // Guitar Pro 5 files state for every change of the mixer whether it has a wah.
    for beat in song.tracks.iter_mut().flat_map(beats_mut) {
        if let Some(change) = &mut beat.effect.mix_table_change {
            change.wah = change.wah.take().filter(|wah| *wah != WahEffect::default());
        }
    }
    share_text(&mut song.transcriber, &mut song.writer);
    share_text(&mut song.instructions, &mut song.comments);
    move_tempo_changes(song);
    restore(song);
    to_track_lyrics(song);
    song.lyrics = Lyrics::default();
}

/// Gives both fields the same text. The crate reads and writes one of them for Guitar Pro 3 to 5
/// and the other for `.gp` and `.gpx`.
pub(crate) fn share_text(first: &mut String, second: &mut String) {
    if first.is_empty() {
        first.clone_from(second);
    } else {
        second.clone_from(first);
    }
}

/// Reverses the order of the strings; all notes keep their pitch.
pub(crate) fn reverse_strings(track: &mut Track) {
    let count = track.strings.len();
    let Ok(highest) = i8::try_from(count) else {
        return;
    };
    let turned = |string: i8| {
        if (1..=highest).contains(&string) {
            highest + 1 - string
        } else {
            string
        }
    };
    track.strings.reverse();
    for (number, string) in (1..).zip(&mut track.strings) {
        string.0 = number;
    }
    for beat in beats_mut(track) {
        for note in &mut beat.notes {
            note.string = turned(note.string);
        }
        if let Some(chord) = &mut beat.effect.chord {
            chord.strings.truncate(count);
            chord.strings.reverse();
            chord.fingerings.truncate(count);
            chord.fingerings.reverse();
            for barre in &mut chord.barres {
                (barre.start, barre.end) = (turned(barre.end), turned(barre.start));
            }
        }
    }
}

/// Whether the format stores the lowest line of the tablature first.
fn is_lowest_first(track: &Track, format: FileKind) -> bool {
    if track.percussion_track {
        return false;
    }
    match format {
        FileKind::Gp3 | FileKind::Gp4 | FileKind::Gp5 => false,
        FileKind::Gpx | FileKind::Gp => true,
        // Only most neighbours, because a banjo or a ukulele has one string out of order.
        FileKind::MuseScore | FileKind::MusicXml | FileKind::ScoreJson => {
            let neighbours = track.strings.iter().zip(track.strings.iter().skip(1));
            let ascending = neighbours
                .filter(|(string, next)| string.1 < next.1)
                .count();
            ascending * 2 > track.strings.len().saturating_sub(1)
        }
    }
}

/// Moves tempo changes at the start of a measure from the beats to the measure headers, and the
/// one of the first measure to the song.
fn move_tempo_changes(song: &mut Song) {
    for (bar, header) in song.measure_headers.iter_mut().enumerate() {
        let measures = song
            .tracks
            .iter_mut()
            .filter_map(|track| track.measures.get_mut(bar));
        for voice in measures.flat_map(|measure| &mut measure.voices) {
            let Some(beat) = voice.beats.first_mut() else {
                continue;
            };
            let Some(change) = &mut beat.effect.mix_table_change else {
                continue;
            };
            // A change that takes some beats does not happen at the start of the measure.
            if let Some(tempo) = change.tempo.take_if(|tempo| tempo.duration == 0) {
                header.tempo = i32::from(tempo.value);
                if is_without_effect(change) {
                    beat.effect.mix_table_change = None;
                }
            }
        }
    }
    if let Some(first) = song.measure_headers.first_mut()
        && first.tempo > 0
    {
        song.tempo = i16::try_from(first.tempo).unwrap_or(i16::MAX);
        first.tempo = 0;
    }
}

/// Restores what follows from the structure of the song: numbers, positions, indices, the number
/// of measures per track and the MIDI channels.
pub(crate) fn restore(song: &mut Song) {
    let mut start = QUARTER;
    for (number, header) in (1..).zip(&mut song.measure_headers) {
        header.number = number;
        header.start = start;
        start += measure_ticks(&header.time_signature);
    }
    for channel in song.channels.len()..usize::from(MIDI_CHANNEL_COUNT) {
        let channel = u8::try_from(channel).unwrap_or(u8::MAX);
        song.channels.push(MidiChannel {
            channel,
            effect_channel: channel,
            ..MidiChannel::default()
        });
    }
    for index in 0..song.tracks.len() {
        if song.tracks[index].channel_index >= song.channels.len() {
            song.tracks[index].channel_index = if song.tracks[index].percussion_track {
                usize::from(DEFAULT_PERCUSSION_CHANNEL)
            } else {
                free_channel(song).unwrap_or(0)
            };
        }
    }
    let headers = &song.measure_headers;
    for (index, track) in song.tracks.iter_mut().enumerate() {
        track.number = i32::try_from(index + 1).unwrap_or(i32::MAX);
        track.measures.truncate(headers.len());
        for header in headers.iter().skip(track.measures.len()) {
            track.measures.push(empty_measure(&header.time_signature));
        }
        for (bar, (measure, header)) in track.measures.iter_mut().zip(headers).enumerate() {
            measure.number = bar + 1;
            measure.start = header.start;
            measure.track_index = index;
            measure.header_index = bar;
            measure.time_signature = header.time_signature.clone();
            measure.key_signature = header.key_signature.clone();
            for voice in &mut measure.voices {
                voice.measure_index = i16::try_from(bar).unwrap_or(i16::MAX);
                // The crate counts the positions of beats from the start of their measure.
                let mut start = QUARTER;
                for beat in &mut voice.beats {
                    beat.start = Some(start);
                    start += beat_ticks(beat);
                }
            }
        }
    }
}

fn beats_mut(track: &mut Track) -> impl Iterator<Item = &mut Beat> {
    voices_mut(track).flat_map(|voice| &mut voice.beats)
}

/// These files do not state the speed in a way that the crate reads. It assumes quarter notes,
/// which Guitar Pro 3 to 5 cannot hold.
fn set_trill_speed(song: &mut Song) {
    let beats = song.tracks.iter_mut().flat_map(beats_mut);
    for note in beats.flat_map(|beat| &mut beat.notes) {
        if let Some(trill) = &mut note.effect.trill {
            trill.duration.value = DEFAULT_TRILL_SPEED;
        }
    }
}

pub(crate) fn voices_mut(track: &mut Track) -> impl Iterator<Item = &mut Voice> {
    let measures = track.measures.iter_mut();
    measures.flat_map(|measure| &mut measure.voices)
}

/// Marks the beats of grace notes that `.gp` and `.gpx` files have. The crate gives their notes a
/// grace note with the note's own fret, which Guitar Pro 5 songs may contain as well.
fn mark_grace_beats(song: &mut Song) {
    for beat in song.tracks.iter_mut().flat_map(beats_mut) {
        for grace in beat
            .notes
            .iter_mut()
            .filter_map(|note| note.effect.grace.as_mut())
        {
            grace.duration = 0;
        }
    }
}

/// Whether nothing is left of a change of mixer settings.
fn is_without_effect(change: &MixTableChange) -> bool {
    // The name of a tempo belongs to the tempo, which has been moved.
    let rest = MixTableChange {
        tempo_name: String::new(),
        hide_tempo: false,
        use_rse: false,
        ..change.clone()
    };
    rest == MixTableChange {
        use_rse: false,
        hide_tempo: false,
        tempo_name: String::new(),
        rse: RseInstrument::default(),
        ..MixTableChange::default()
    }
}

/// The first MIDI channel that no track uses and that is not for percussion.
pub(crate) fn free_channel(song: &Song) -> Option<usize> {
    let used = |slot: usize| {
        song.tracks.iter().any(|track| {
            let effect = song.channels.get(track.channel_index);
            track.channel_index == slot
                || effect.is_some_and(|channel| usize::from(channel.effect_channel) == slot)
        })
    };
    (0..usize::from(MIDI_CHANNEL_COUNT))
        .find(|&slot| slot % 16 != usize::from(DEFAULT_PERCUSSION_CHANNEL) && !used(slot))
}

/// A measure with one voice of rests that fill it.
pub(crate) fn empty_measure(signature: &TimeSignature) -> Measure {
    let mut left = measure_ticks(signature);
    let mut beats = Vec::new();
    for value in [1, 2, 4, 8, 16, 32, 64, 128u16] {
        let ticks = 4 * QUARTER / i64::from(value);
        while left >= ticks {
            left -= ticks;
            beats.push(Beat {
                status: BeatStatus::Rest,
                duration: Duration {
                    value,
                    ..Duration::default()
                },
                ..Beat::default()
            });
        }
    }
    Measure {
        voices: vec![Voice {
            beats,
            ..Voice::default()
        }],
        ..Measure::default()
    }
}

#[cfg(test)]
mod tests {
    use guitarpro::BeatStatus;
    use guitarpro::model::legacy::mix_table::MixTableItem;

    use super::*;
    use crate::storage::{FileFormat, Gp5Version, decode, encode};
    use crate::test_songs::{self, GUITAR, melody, track};

    fn pitches(track: &Track) -> Vec<i16> {
        let measures = track.measures.iter().flat_map(|measure| &measure.voices);
        measures
            .flat_map(|voice| &voice.beats)
            .flat_map(|beat| &beat.notes)
            .map(|note| i16::from(track.strings[note.string as usize - 1].1) + note.value)
            .collect()
    }

    fn debug<T: std::fmt::Debug>(value: &T) -> String {
        format!("{value:?}")
    }

    #[test]
    fn reversing_strings_keeps_pitches_and_chords() {
        let song = test_songs::chords();
        let original = &song.tracks[0];
        let mut track = original.clone();
        reverse_strings(&mut track);
        assert_eq!(track.strings[0], (1, 40));
        assert_eq!(track.strings[5], (6, 64));
        assert_eq!(pitches(&track), pitches(original));
        let shape = |track: &Track| {
            let beat = &track.measures[0].voices[0].beats[0];
            beat.effect.chord.as_ref().unwrap().strings.clone()
        };
        assert_eq!(shape(original), [0, 1, 2, 2, 0, -1]);
        assert_eq!(shape(&track), [-1, 0, 2, 2, 1, 0]);
        reverse_strings(&mut track);
        assert_eq!(debug(&track), debug(original));
    }

    #[test]
    fn cuts_padded_chord_diagrams_before_reversing() {
        let mut song = test_songs::chords();
        let track = &mut song.tracks[0];
        let chord = track.measures[0].voices[0].beats[0].effect.chord.as_mut();
        chord.unwrap().strings = vec![0, 1, 2, 2, 0, -1, -1];
        reverse_strings(track);
        let chord = &track.measures[0].voices[0].beats[0].effect.chord;
        assert_eq!(chord.as_ref().unwrap().strings, [-1, 0, 2, 2, 1, 0]);
    }

    #[test]
    fn finds_the_order_by_format_or_by_neighbouring_strings() {
        let with = |tuning: &[i8]| track("t", tuning, 25, vec![]);
        let reversed = |tuning: &[i8]| {
            let mut tuning = tuning.to_vec();
            tuning.reverse();
            with(&tuning)
        };
        for tuning in [&GUITAR[..], &[69, 64, 60, 67], &[62, 59, 55, 50, 67]] {
            for format in [FileKind::MuseScore, FileKind::MusicXml, FileKind::ScoreJson] {
                assert!(!is_lowest_first(&with(tuning), format), "{tuning:?}");
                assert!(is_lowest_first(&reversed(tuning), format), "{tuning:?}");
            }
            for format in [FileKind::Gpx, FileKind::Gp] {
                assert!(is_lowest_first(&with(tuning), format));
            }
            for format in [FileKind::Gp3, FileKind::Gp4, FileKind::Gp5] {
                assert!(!is_lowest_first(&reversed(tuning), format));
            }
        }
        for format in FileKind::ALL {
            assert!(!is_lowest_first(&test_songs::drums(vec![]), format));
        }
    }

    #[test]
    fn moves_tempo_changes_from_beats_to_measures() {
        let mut song = test_songs::tempo_changes();
        for (bar, beat, tempo) in [(0, 0, 100), (3, 0, 80), (3, 2, 70)] {
            let beat = &mut song.tracks[0].measures[bar].voices[0].beats[beat];
            beat.effect.mix_table_change = Some(MixTableChange {
                tempo: Some(MixTableItem {
                    value: tempo,
                    ..MixTableItem::default()
                }),
                ..MixTableChange::default()
            });
        }
        let file = encode(&song, FileFormat::Gp5(Gp5Version::V5_10), &[]).unwrap();
        let mut song = decode(&file.bytes).unwrap().song;
        normalize(&mut song, FileKind::Gp5);
        assert_eq!(song.tempo, 100);
        let tempos: Vec<_> = song
            .measure_headers
            .iter()
            .map(|header| header.tempo)
            .collect();
        assert_eq!(tempos, [0, 0, 0, 80, 0, 0, 0, 0]);
        let beats = &song.tracks[0].measures[3].voices[0].beats;
        assert_eq!(beats[0].effect.mix_table_change, None);
        let within = beats[2].effect.mix_table_change.as_ref().unwrap();
        assert_eq!(within.tempo.as_ref().unwrap().value, 70);
    }

    #[test]
    fn keeps_tempo_changes_of_gp_files_in_the_measures() {
        let file = encode(&test_songs::tempo_changes(), FileFormat::Gp, &[]).unwrap();
        let mut song = decode(&file.bytes).unwrap().song;
        normalize(&mut song, FileKind::Gp);
        assert_eq!(song.tempo, 120);
        let tempos: Vec<_> = song
            .measure_headers
            .iter()
            .map(|header| header.tempo)
            .collect();
        assert_eq!(tempos, [0, 0, 90, 0, 150, 0, 0, 100]);
    }

    #[test]
    fn moves_lyrics_to_track_and_beats() {
        let expected = test_songs::lyrics();
        let mut song = expected.clone();
        let track = &mut song.tracks[0];
        let lines = std::mem::take(&mut track.lyrics);
        for beat in &mut track.measures[1].voices[0].beats {
            beat.lyrics.clear();
        }
        song.lyrics = Lyrics {
            track_choice: 1,
            lines,
        };
        let file = encode(&song, FileFormat::Gp5(Gp5Version::V5_10), &[]).unwrap();
        let mut song = decode(&file.bytes).unwrap().song;
        normalize(&mut song, FileKind::Gp5);
        assert_eq!(song.tracks[0].lyrics, expected.tracks[0].lyrics);
        let sung = |song: &Song| {
            let beats = &song.tracks[0].measures[1].voices[0].beats;
            beats
                .iter()
                .map(|beat| beat.lyrics.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(sung(&song), sung(&expected));
        assert_eq!(song.lyrics, Lyrics::default(), "there is only one copy");
    }

    #[test]
    fn marks_the_grace_beats_of_gp_files() {
        let (song, names) = test_songs::note_attributes();
        let place = names.iter().position(|name| *name == "grace").unwrap();
        let grace = |format: FileFormat| {
            let bytes = encode(&song, format, &[]).unwrap().bytes;
            let mut song = decode(&bytes).unwrap().song;
            normalize(&mut song, format.kind());
            let beats = &song.tracks[0].measures[place / 4].voices[0].beats;
            beats[place % 4].notes[0]
                .effect
                .grace
                .clone()
                .unwrap()
                .duration
        };
        assert_eq!(grace(FileFormat::Gp), 0);
        assert_eq!(grace(FileFormat::Gp5(Gp5Version::V5_10)), 32);
    }

    #[test]
    fn restores_numbers_positions_and_channels() {
        let expected = test_songs::band();
        let mut song = expected.clone();
        song.channels.truncate(3);
        for header in &mut song.measure_headers {
            (header.number, header.start) = (7, 7);
        }
        for track in &mut song.tracks {
            track.number = 9;
            for measure in &mut track.measures {
                (measure.number, measure.start) = (9, 9);
                (measure.track_index, measure.header_index) = (9, 9);
                measure.voices[0].measure_index = 9;
                measure.voices[0].beats[1].start = None;
            }
        }
        song.tracks[1].measures.truncate(5);
        song.tracks[2].measures.push(Measure::default());
        song.tracks[2].channel_index = 500;
        restore(&mut song);
        assert_eq!(song.channels.len(), 64);
        assert_eq!(
            debug(&song.measure_headers),
            debug(&expected.measure_headers)
        );
        assert_eq!(debug(&song.tracks[0]), debug(&expected.tracks[0]));
        assert_eq!(song.tracks[1].measures.len(), 8);
        let added = &song.tracks[1].measures[7].voices[0].beats;
        assert_eq!(added.iter().map(beat_ticks).sum::<i64>(), 3 * QUARTER);
        assert_eq!(added[0].status, BeatStatus::Rest);
        assert_eq!(song.tracks[2].measures.len(), 8);
        assert_eq!(song.tracks[2].channel_index, 9, "drums play on channel 10");
        let once = debug(&song);
        restore(&mut song);
        assert_eq!(debug(&song), once);
    }

    #[test]
    fn keeps_transcriber_and_instructions_where_every_format_finds_them() {
        let mut song = test_songs::band();
        (song.writer, song.comments) = ("Ada".to_owned(), "slowly".to_owned());
        normalize(&mut song, FileKind::Gp5);
        assert_eq!(
            (song.transcriber.as_str(), song.writer.as_str()),
            ("Ada", "Ada")
        );
        assert_eq!(
            (song.instructions.as_str(), song.comments.as_str()),
            ("slowly", "slowly")
        );
    }

    #[test]
    fn the_test_songs_are_in_normal_form() {
        let mut song = test_songs::band();
        song.tracks[0].measures[0].voices[0].beats = melody(1);
        restore(&mut song);
        let before = debug(&song);
        normalize(&mut song, FileKind::Gp5);
        assert_eq!(debug(&song), before);
    }
}
