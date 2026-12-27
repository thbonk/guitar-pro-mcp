//
//   graces.rs
//   guitar_pro_mcp::domain::graces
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

//! Grace notes in their two forms: on the note that follows (Guitar Pro 3 to 5), or as a beat of
//! their own that takes no time (`.gp` and `.gpx`), marked by the grace duration 0.

use guitarpro::model::legacy::effects::GraceEffect;
use guitarpro::model::legacy::key_signature::Duration;
use guitarpro::{Beat, BeatStatus, GraceEffectTransition, Note, NoteType, SlideType, Song};

use super::normal::voices_mut;
use super::time::is_grace_beat;

/// The note values that a grace note on a note can have.
const SLOWEST: u16 = 16;
const FASTEST: u16 = 64;

/// Turns grace notes on notes into beats of their own.
pub(super) fn to_beats(song: &mut Song) {
    for voice in song.tracks.iter_mut().flat_map(voices_mut) {
        let mut beats = Vec::with_capacity(voice.beats.len());
        for mut beat in voice.beats.drain(..) {
            if !is_grace_beat(&beat) {
                beats.extend(split_off(&mut beat));
            }
            beats.push(beat);
        }
        voice.beats = beats;
    }
}

/// Turns grace beats into grace notes on the following beat. Of several grace beats in a row, the
/// last one is kept, and a note without a following note on its string is dropped, because Guitar
/// Pro 3 to 5 cannot hold them.
pub(super) fn to_notes(song: &mut Song) {
    for voice in song.tracks.iter_mut().flat_map(voices_mut) {
        let mut beats = Vec::with_capacity(voice.beats.len());
        let mut waiting = None;
        for mut beat in voice.beats.drain(..) {
            if is_grace_beat(&beat) {
                waiting = Some(beat);
                continue;
            }
            if let Some(grace) = waiting.take() {
                attach(&grace, &mut beat);
            }
            beats.push(beat);
        }
        voice.beats = beats;
    }
}

/// Takes the grace notes off the notes of a beat and returns them as a beat.
fn split_off(beat: &mut Beat) -> Option<Beat> {
    let mut value = SLOWEST;
    let mut notes = Vec::new();
    for note in &mut beat.notes {
        let Some(grace) = note.effect.grace.take() else {
            continue;
        };
        value = u16::from(grace.duration);
        let mut played = Note {
            value: i16::from(grace.fret),
            string: note.string,
            velocity: grace.velocity,
            kind: if grace.is_dead {
                NoteType::Dead
            } else {
                NoteType::Normal
            },
            ..Note::default()
        };
        played.effect.hammer = grace.transition == GraceEffectTransition::Hammer;
        if grace.transition == GraceEffectTransition::Slide {
            played.effect.slides = vec![SlideType::LegatoSlideTo];
        }
        played.effect.grace = Some(GraceEffect {
            duration: 0,
            ..grace
        });
        notes.push(played);
    }
    (!notes.is_empty()).then(|| Beat {
        notes,
        duration: Duration {
            value: note_value(value),
            ..Duration::default()
        },
        status: BeatStatus::Normal,
        ..Beat::default()
    })
}

/// Puts the notes of a grace beat on those notes of `beat` that share their string.
fn attach(grace_beat: &Beat, beat: &mut Beat) {
    let duration = u8::try_from(note_value(grace_beat.duration.value)).unwrap_or(u8::MAX);
    for played in &grace_beat.notes {
        let target = beat
            .notes
            .iter_mut()
            .find(|note| note.string == played.string);
        if let (Some(target), Some(grace)) = (target, &played.effect.grace) {
            target.effect.grace = Some(GraceEffect {
                duration,
                ..grace.clone()
            });
        }
    }
}

/// The nearest note value that a grace note can have.
pub(super) fn note_value(value: u16) -> u16 {
    value.clamp(SLOWEST, FASTEST)
}

#[cfg(test)]
mod tests {
    use super::super::time::beat_ticks;
    use super::*;
    use crate::test_songs::{self, frets};

    fn with_beats(beats: Vec<Beat>) -> Song {
        let mut song = test_songs::band();
        song.tracks[0].measures[0].voices[0].beats = beats;
        song
    }

    fn beats(song: &Song) -> &[Beat] {
        &song.tracks[0].measures[0].voices[0].beats
    }

    fn graced(transition: GraceEffectTransition) -> Beat {
        let mut beat = frets(4, &[(1, 7), (2, 7)]);
        beat.notes[0].effect.grace = Some(GraceEffect {
            duration: 32,
            fret: 5,
            transition,
            velocity: 79,
            ..GraceEffect::default()
        });
        beat
    }

    #[test]
    fn both_directions_restore_the_original() {
        use GraceEffectTransition::{Hammer, None, Slide};
        for transition in [None, Hammer, Slide] {
            let original = with_beats(vec![frets(2, &[(3, 1)]), graced(transition)]);
            let mut song = original.clone();
            to_beats(&mut song);
            assert_eq!(beats(&song).len(), 3);
            let grace = &beats(&song)[1];
            assert_eq!((beat_ticks(grace), grace.duration.value), (0, 32));
            assert_eq!((grace.notes[0].string, grace.notes[0].value), (1, 5));
            assert!(
                beats(&song)[2]
                    .notes
                    .iter()
                    .all(|note| note.effect.grace.is_none())
            );
            to_notes(&mut song);
            assert_eq!(
                format!("{:?}", beats(&song)),
                format!("{:?}", beats(&original))
            );
        }
    }

    #[test]
    fn converts_only_what_the_target_can_hold() {
        let grace_beat = |string: i8, fret: i16| {
            let mut song = with_beats(vec![Beat {
                ..frets(4, &[(string, fret)])
            }]);
            let note = &mut song.tracks[0].measures[0].voices[0].beats[0].notes[0];
            note.effect.grace = Some(GraceEffect {
                duration: 0,
                fret: fret as i8,
                ..GraceEffect::default()
            });
            beats(&song)[0].clone()
        };
        let mut song = with_beats(vec![
            grace_beat(1, 3),
            grace_beat(1, 4),
            frets(4, &[(1, 5)]),
            grace_beat(2, 3),
            frets(4, &[(1, 5)]),
            grace_beat(1, 9),
        ]);
        to_notes(&mut song);
        let graces = beats(&song)
            .iter()
            .map(|beat| beat.notes[0].effect.grace.as_ref());
        let graces: Vec<_> = graces
            .map(|grace| grace.map(|grace| (grace.fret, grace.duration)))
            .collect();
        assert_eq!(
            graces,
            [Some((4, 16)), None],
            "quarter notes become sixteenths"
        );
    }
}
