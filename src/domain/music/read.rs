//
//   read.rs
//   guitar_pro_mcp::domain::music::read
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

//! From the crate's beats and notes to the compact form.

use guitarpro::model::legacy::beat::Hairpin;
use guitarpro::model::legacy::effects::{
    BendEffect, GraceEffect, HarmonicEffect, MIN_VELOCITY, VELOCITY_INCREMENT,
};
use guitarpro::model::legacy::key_signature::Duration;
use guitarpro::model::legacy::mix_table::{MixTableChange, MixTableItem};
use guitarpro::{
    Beat, BeatStatus, BeatStrokeDirection, Fingering, GraceEffectTransition, HarmonicType, Note,
    NoteType, Octave, SlapEffect, SlideType, Track, Voice,
};

use super::super::names::{percussion_name, pitch_name, program_name};
use super::super::time::is_grace_beat;
use super::{
    Accent, BeatForm, Change, CurvePoint, Direction, Dynamic, Finger, GraceBeat, GraceNote,
    HairpinForm, Harmonic, HarmonicKind, NoteForm, OctaveShift, Slide, Stroke, Technique,
    Transition, Trill, Tuplet,
};

pub(super) const CENTS_PER_QUARTER_TONE: i16 = 25;
pub(super) const DEFAULT_GRACE_DURATION: u8 = 32;
pub(in crate::domain) const DEFAULT_TRILL_SPEED: u16 = 16;

/// Reads a beat; `percussion` says that the frets are percussion keys.
pub(crate) fn read_beat(beat: &Beat, percussion: bool) -> BeatForm {
    let effect = &beat.effect;
    let grace = is_grace_beat(beat);
    BeatForm {
        duration: beat.duration.value,
        dots: match (beat.duration.dotted, beat.duration.double_dotted) {
            (_, true) => 2,
            (true, false) => 1,
            (false, false) => 0,
        },
        tuplet: tuplet(&beat.duration),
        notes: beat
            .notes
            .iter()
            .map(|note| read_note(note, percussion))
            .collect(),
        grace: grace.then(|| {
            let on_beat = |note: &Note| {
                note.effect
                    .grace
                    .as_ref()
                    .is_some_and(|grace| grace.is_on_beat)
            };
            if beat.notes.iter().any(on_beat) {
                GraceBeat::OnBeat
            } else {
                GraceBeat::BeforeBeat
            }
        }),
        empty: beat.status == BeatStatus::Empty,
        text: text(&beat.text),
        chord: effect.chord.as_ref().map(|chord| chord.name.clone()),
        syllables: syllables(&beat.lyrics),
        stroke: direction(&effect.stroke.direction).map(|direction| Stroke {
            direction,
            speed: Some(effect.stroke.value).filter(|&speed| speed != 0),
        }),
        arpeggio: direction(&effect.arpeggio),
        pick: direction(&effect.pick_stroke),
        rasgueado: effect.has_rasgueado,
        fade_in: effect.fade_in,
        vibrato: effect.vibrato,
        technique: match effect.slap_effect {
            SlapEffect::None => None,
            SlapEffect::Tapping => Some(Technique::Tapping),
            SlapEffect::Slapping => Some(Technique::Slapping),
            SlapEffect::Popping => Some(Technique::Popping),
        },
        tremolo_bar: effect.tremolo_bar.as_ref().map(curve).unwrap_or_default(),
        octave: match beat.octave {
            Octave::None => None,
            Octave::Ottava => Some(OctaveShift::Up),
            Octave::Quindicesima => Some(OctaveShift::TwoUp),
            Octave::OttavaBassa => Some(OctaveShift::Down),
            Octave::QuindicesimaBassa => Some(OctaveShift::TwoDown),
        },
        hairpin: beat.hairpin.map(|hairpin| match hairpin {
            Hairpin::Crescendo => HairpinForm::Crescendo,
            Hairpin::Decrescendo => HairpinForm::Decrescendo,
        }),
        slur_start: beat.legato.origin,
        slur_end: beat.legato.destination,
        change: effect
            .mix_table_change
            .as_ref()
            .map(change)
            .filter(|change| *change != Change::default()),
    }
}

/// Reads the beats of a voice. A voice that only holds empty places has none.
pub(crate) fn read_voice(voice: &Voice, percussion: bool) -> Vec<BeatForm> {
    if voice
        .beats
        .iter()
        .all(|beat| beat.status == BeatStatus::Empty && beat.notes.is_empty())
    {
        return Vec::new();
    }
    voice
        .beats
        .iter()
        .map(|beat| read_beat(beat, percussion))
        .collect()
}

/// Whether the beats are only rests without any other attribute.
pub(crate) fn is_silent(beats: &[BeatForm]) -> bool {
    beats.iter().all(|beat| {
        *beat
            == BeatForm {
                duration: beat.duration,
                dots: beat.dots,
                tuplet: beat.tuplet,
                empty: beat.empty,
                ..BeatForm::default()
            }
    })
}

/// Adds the pitches of the notes, which depend on tuning and capo of the track.
pub(crate) fn show_pitches(beats: &mut [BeatForm], track: &Track) {
    let open_strings = |string: i8| {
        let index = usize::try_from(string).ok()?.checked_sub(1)?;
        track.strings.get(index).map(|string| i32::from(string.1))
    };
    for note in beats.iter_mut().flat_map(|beat| &mut beat.notes) {
        let open = note.string.and_then(open_strings);
        if let (Some(open), Some(fret), false) = (open, note.fret, note.dead) {
            note.pitch = Some(pitch_name(open + track.offset + i32::from(fret)));
        }
    }
}

pub(super) fn read_note(note: &Note, percussion: bool) -> NoteForm {
    let effect = &note.effect;
    NoteForm {
        string: (!percussion).then_some(note.string),
        fret: (!percussion).then_some(note.value),
        percussion: percussion.then_some(note.value),
        name: percussion
            .then(|| percussion_name(note.value))
            .flatten()
            .map(str::to_owned),
        pitch: None,
        tie: note.kind == NoteType::Tie,
        dead: note.kind == NoteType::Dead,
        ghost: effect.ghost_note,
        accent: match (effect.accentuated_note, effect.heavy_accentuated_note) {
            (_, true) => Some(Accent::Heavy),
            (true, false) => Some(Accent::Normal),
            (false, false) => None,
        },
        dynamic: dynamic(note.velocity),
        let_ring: effect.let_ring,
        palm_mute: effect.palm_mute,
        staccato: effect.staccato,
        vibrato: effect.vibrato,
        hammer: effect.hammer,
        slides: effect.slides.iter().filter_map(slide).collect(),
        bend: effect.bend.as_ref().map(curve).unwrap_or_default(),
        harmonic: effect.harmonic.as_ref().map(harmonic),
        grace: effect.grace.as_ref().and_then(grace_note),
        trill: effect.trill.as_ref().map(|trill| Trill {
            fret: trill.fret,
            speed: Some(trill.duration.value).filter(|&speed| speed != DEFAULT_TRILL_SPEED),
        }),
        tremolo_picking: effect
            .tremolo_picking
            .as_ref()
            .map(|picking| picking.duration.value),
        left_finger: finger(&effect.left_hand_finger),
        right_finger: finger(&effect.right_hand_finger),
        ornament: effect.ornament.clone(),
    }
}

fn text(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

/// The syllables without empty ones at the end.
pub(super) fn syllables(lines: &[String]) -> Vec<String> {
    let used = lines.iter().rposition(|syllable| !syllable.is_empty());
    lines[..used.map_or(0, |last| last + 1)].to_vec()
}

fn tuplet(duration: &Duration) -> Option<Tuplet> {
    let tuplet = Tuplet {
        notes: duration.tuplet_enters,
        in_time_of: duration.tuplet_times,
    };
    (tuplet.notes != tuplet.in_time_of).then_some(tuplet)
}

fn direction(direction: &BeatStrokeDirection) -> Option<Direction> {
    match direction {
        BeatStrokeDirection::None => None,
        BeatStrokeDirection::Up => Some(Direction::Up),
        BeatStrokeDirection::Down => Some(Direction::Down),
    }
}

/// The points of a curve. Without points, the value is reached at the end.
fn curve(bend: &BendEffect) -> Vec<CurvePoint> {
    if bend.points.is_empty() {
        let end = i8::try_from(bend.value / CENTS_PER_QUARTER_TONE).unwrap_or(i8::MAX);
        return [(0, 0), (bend.max_position, end)]
            .map(|(at, quarter_tones)| CurvePoint {
                at,
                quarter_tones,
                vibrato: false,
            })
            .to_vec();
    }
    let points = bend.points.iter().map(|point| CurvePoint {
        at: point.position,
        quarter_tones: point.value,
        vibrato: point.vibrato,
    });
    points.collect()
}

fn change(change: &MixTableChange) -> Change {
    let items = [
        &change.instrument,
        &change.volume,
        &change.balance,
        &change.chorus,
        &change.reverb,
        &change.phaser,
        &change.tremolo,
    ];
    let items = || items.into_iter().flatten();
    let value = |item: &Option<MixTableItem>| item.as_ref().map(|item| item.value);
    Change {
        tempo: value(&change.tempo),
        tempo_name: text(&change.tempo_name),
        instrument: value(&change.instrument).map(|program| program_name(program.into())),
        volume: value(&change.volume),
        pan: value(&change.balance),
        chorus: value(&change.chorus),
        reverb: value(&change.reverb),
        phaser: value(&change.phaser),
        tremolo: value(&change.tremolo),
        wah: change.wah.as_ref().map(|wah| wah.value),
        transition: items()
            .chain(&change.tempo)
            .map(|item| item.duration)
            .max()
            .unwrap_or(0),
        all_tracks: items().any(|item| item.all_tracks),
    }
}

/// The dynamic marking next to a velocity; the usual forte is left out.
pub(super) fn dynamic(velocity: i16) -> Option<Dynamic> {
    let step = (velocity - MIN_VELOCITY + VELOCITY_INCREMENT / 2).div_euclid(VELOCITY_INCREMENT);
    Some(match step {
        ..=0 => Dynamic::Ppp,
        1 => Dynamic::Pp,
        2 => Dynamic::P,
        3 => Dynamic::Mp,
        4 => Dynamic::Mf,
        5 => return None,
        6 => Dynamic::Ff,
        7.. => Dynamic::Fff,
    })
}

fn slide(slide: &SlideType) -> Option<Slide> {
    match slide {
        SlideType::None => None,
        SlideType::IntoFromAbove => Some(Slide::IntoFromAbove),
        SlideType::IntoFromBelow => Some(Slide::IntoFromBelow),
        SlideType::ShiftSlideTo => Some(Slide::Shift),
        SlideType::LegatoSlideTo => Some(Slide::Legato),
        SlideType::OutDownwards => Some(Slide::OutDownwards),
        SlideType::OutUpWards => Some(Slide::OutUpwards),
    }
}

fn harmonic(harmonic: &HarmonicEffect) -> Harmonic {
    Harmonic {
        kind: match harmonic.kind {
            HarmonicType::Natural => HarmonicKind::Natural,
            HarmonicType::Artificial => HarmonicKind::Artificial,
            HarmonicType::Tapped => HarmonicKind::Tapped,
            HarmonicType::Pinch => HarmonicKind::Pinch,
            HarmonicType::Semi => HarmonicKind::Semi,
        },
        fret: harmonic.fret,
    }
}

/// A grace note on the note itself; those of a grace beat are marked on the beat.
fn grace_note(grace: &GraceEffect) -> Option<GraceNote> {
    (grace.duration != 0).then(|| GraceNote {
        fret: grace.fret,
        duration: Some(grace.duration).filter(|&duration| duration != DEFAULT_GRACE_DURATION),
        transition: match grace.transition {
            GraceEffectTransition::None => None,
            GraceEffectTransition::Slide => Some(Transition::Slide),
            GraceEffectTransition::Bend => Some(Transition::Bend),
            GraceEffectTransition::Hammer => Some(Transition::Hammer),
        },
        on_beat: grace.is_on_beat,
        dead: grace.is_dead,
        dynamic: dynamic(grace.velocity),
    })
}

fn finger(finger: &Fingering) -> Option<Finger> {
    match finger {
        Fingering::Open | Fingering::Unknown(_) => None,
        Fingering::Thumb => Some(Finger::Thumb),
        Fingering::Index => Some(Finger::Index),
        Fingering::Middle => Some(Finger::Middle),
        Fingering::Annular => Some(Finger::Ring),
        Fingering::Little => Some(Finger::Little),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::test_songs::{self, frets, rest};

    /// Reads all beats of the first track and gives those with the name.
    fn read(song: &guitarpro::Song) -> Vec<Value> {
        let measures = song.tracks[0].measures.iter();
        measures
            .flat_map(|measure| read_voice(&measure.voices[0], false))
            .map(|beat| serde_json::to_value(beat).unwrap())
            .collect()
    }

    fn merged(mut base: Value, extra: &Value) -> Value {
        for (key, value) in extra.as_object().unwrap() {
            base[key] = value.clone();
        }
        base
    }

    #[test]
    fn shows_every_attribute_of_a_beat() {
        let (song, names) = test_songs::beat_attributes();
        let expected = [
            ("dotted", json!({"dots": 1})),
            ("eighth", json!({"duration": 8})),
            ("double dotted", json!({"dots": 2})),
            ("sixteenth", json!({"duration": 16})),
            (
                "triplet",
                json!({"duration": 8, "tuplet": {"notes": 3, "in_time_of": 2}}),
            ),
            ("half", json!({"duration": 2})),
            ("text", json!({"text": "slowly"})),
            (
                "stroke down",
                json!({"stroke": {"direction": "down", "speed": 16}}),
            ),
            ("arpeggio", json!({"arpeggio": "up"})),
            ("pick stroke", json!({"pick": "up"})),
            ("rasgueado", json!({"rasgueado": true})),
            ("fade in", json!({"fade_in": true})),
            ("vibrato", json!({"vibrato": true})),
            ("tapping", json!({"technique": "tapping"})),
            ("slapping", json!({"technique": "slapping"})),
            ("popping", json!({"technique": "popping"})),
            (
                "tremolo bar",
                json!({"tremolo_bar": [
                    {"at": 0, "quarter_tones": 0}, {"at": 6, "quarter_tones": -4}, {"at": 12, "quarter_tones": 0}
                ]}),
            ),
            ("octave", json!({"octave": "8va"})),
            ("crescendo", json!({"hairpin": "crescendo"})),
            ("decrescendo", json!({"hairpin": "decrescendo"})),
            ("slur start", json!({"slur_start": true})),
            ("slur end", json!({"slur_end": true})),
            ("syllable", json!({"syllables": ["la"]})),
            ("chord", json!({"chord": "Am"})),
            ("tempo", json!({"change": {"tempo": 90}})),
            (
                "instrument",
                json!({"change": {"instrument": "Distortion Guitar"}}),
            ),
            (
                "mixer",
                json!({"change": {
                    "volume": 8, "pan": 4, "chorus": 3, "reverb": 5, "phaser": 1, "tremolo": 2, "wah": 50, "transition": 2
                }}),
            ),
        ];
        let plain = json!({"duration": 4, "notes": [{"string": 1, "fret": 5}]});
        for (name, beat) in names.iter().zip(read(&song)) {
            if *name == "rest" {
                assert_eq!(beat, json!({"duration": 4}));
                continue;
            }
            let (_, extra) = expected.iter().find(|(known, _)| known == name).unwrap();
            assert_eq!(beat, merged(plain.clone(), extra), "{name}");
        }
    }

    #[test]
    fn shows_every_attribute_of_a_note() {
        let (song, names) = test_songs::note_attributes();
        let expected = [
            ("plain", json!({})),
            ("tie", json!({"tie": true})),
            ("dead", json!({"dead": true})),
            ("ghost", json!({"ghost": true})),
            ("accent", json!({"accent": "normal"})),
            ("heavy accent", json!({"accent": "heavy"})),
            ("pianissimo", json!({"dynamic": "pp"})),
            ("let ring", json!({"let_ring": true})),
            ("palm mute", json!({"palm_mute": true})),
            ("staccato", json!({"staccato": true})),
            ("vibrato", json!({"vibrato": true})),
            ("hammer", json!({"hammer": true})),
            (
                "slide in from below",
                json!({"slides": ["into_from_below"]}),
            ),
            (
                "slide in from above",
                json!({"slides": ["into_from_above"]}),
            ),
            ("shift slide", json!({"slides": ["shift"]})),
            ("legato slide", json!({"slides": ["legato"]})),
            ("slide out down", json!({"slides": ["out_downwards"]})),
            ("slide out up", json!({"slides": ["out_upwards"]})),
            (
                "bend",
                json!({"bend": [
                    {"at": 0, "quarter_tones": 0}, {"at": 6, "quarter_tones": 4}, {"at": 12, "quarter_tones": 0}
                ]}),
            ),
            ("natural harmonic", json!({"harmonic": {"kind": "natural"}})),
            (
                "artificial harmonic",
                json!({"harmonic": {"kind": "artificial", "fret": 12}}),
            ),
            (
                "tapped harmonic",
                json!({"harmonic": {"kind": "tapped", "fret": 19}}),
            ),
            ("pinch harmonic", json!({"harmonic": {"kind": "pinch"}})),
            ("semi harmonic", json!({"harmonic": {"kind": "semi"}})),
            (
                "grace",
                json!({"grace": {"fret": 5, "transition": "hammer"}}),
            ),
            ("trill", json!({"trill": {"fret": 9, "speed": 32}})),
            ("tremolo picking", json!({"tremolo_picking": 16})),
            ("left finger", json!({"left_finger": "ring"})),
            ("right finger", json!({"right_finger": "thumb"})),
            ("ornament", json!({"ornament": "Turn"})),
        ];
        assert_eq!(expected.len(), names.len());
        let plain = json!({"string": 2, "fret": 7});
        for ((name, extra), beat) in expected.iter().zip(read(&song)) {
            let note = merged(plain.clone(), extra);
            assert_eq!(beat, json!({"duration": 4, "notes": [note]}), "{name}");
        }
    }

    #[test]
    fn what_is_shown_can_be_read_back() {
        for (song, _) in [test_songs::beat_attributes(), test_songs::note_attributes()] {
            for measure in &song.tracks[0].measures {
                let beats = read_voice(&measure.voices[0], false);
                let json = serde_json::to_string(&beats).unwrap();
                assert_eq!(serde_json::from_str::<Vec<BeatForm>>(&json).unwrap(), beats);
            }
        }
    }

    #[test]
    fn shows_every_dynamic() {
        let dynamics = (0..8).map(|step| {
            let mut beat = frets(4, &[(1, 5)]);
            beat.notes[0].velocity = 15 + 16 * step;
            let note = serde_json::to_value(&read_beat(&beat, false).notes[0]).unwrap();
            note["dynamic"].as_str().map(str::to_owned)
        });
        let expected = ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"];
        let expected = expected.map(|name| (name != "f").then(|| name.to_owned()));
        assert_eq!(dynamics.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn shows_grace_beats_and_bends_without_points() {
        let mut beat = frets(8, &[(1, 5)]);
        beat.notes[0].effect.grace = Some(GraceEffect {
            duration: 0,
            fret: 5,
            is_on_beat: true,
            ..GraceEffect::default()
        });
        beat.notes[0].effect.bend = Some(BendEffect {
            value: 100,
            ..BendEffect::default()
        });
        let expected = json!({"duration": 8, "grace": "on_beat", "notes": [{"string": 1, "fret": 5, "bend": [
            {"at": 0, "quarter_tones": 0}, {"at": 12, "quarter_tones": 4}
        ]}]});
        assert_eq!(
            serde_json::to_value(read_beat(&beat, false)).unwrap(),
            expected
        );
    }

    #[test]
    fn shows_percussion_keys_with_names() {
        let beat = read_beat(&frets(4, &[(1, 36), (2, 38), (3, 120)]), true);
        assert_eq!(
            serde_json::to_value(beat.notes).unwrap(),
            json!([
                {"percussion": 36, "name": "Bass Drum"},
                {"percussion": 38, "name": "Acoustic Snare"},
                {"percussion": 120},
            ])
        );
    }

    #[test]
    fn shows_pitches_with_capo() {
        let mut track = test_songs::band().tracks[0].clone();
        track.offset = 2;
        let mut dead = frets(4, &[(6, 3)]);
        dead.notes[0].kind = NoteType::Dead;
        let beats = [frets(4, &[(1, 0), (2, 1)]), dead];
        let mut beats = beats.map(|beat| read_beat(&beat, false));
        show_pitches(&mut beats, &track);
        let pitches = beats[0].notes.iter().map(|note| note.pitch.as_deref());
        assert_eq!(pitches.collect::<Vec<_>>(), [Some("F#4"), Some("D4")]);
        assert_eq!(beats[1].notes[0].pitch, None, "a dead note has no pitch");
    }

    #[test]
    fn recognizes_silence() {
        let empty = Beat {
            status: BeatStatus::Empty,
            ..Beat::default()
        };
        let voice = |beats: Vec<Beat>| Voice {
            beats,
            ..Voice::default()
        };
        assert!(read_voice(&voice(vec![empty.clone()]), false).is_empty());
        let mixed = read_voice(&voice(vec![rest(2), empty]), false);
        assert_eq!(mixed.len(), 2);
        assert!(mixed[1].empty);
        assert!(is_silent(&[]));
        assert!(is_silent(&read_voice(
            &voice(vec![rest(2), rest(2)]),
            false
        )));
        let mut text = rest(4);
        text.text = "Fine".to_owned();
        assert!(!is_silent(&read_voice(&voice(vec![text]), false)));
        assert!(!is_silent(&read_voice(
            &voice(vec![frets(4, &[(1, 0)])]),
            false
        )));
    }
}
