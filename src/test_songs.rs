//
//   test_songs.rs
//   guitar_pro_mcp::test_songs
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

//! Songs for tests, built in code, so that no file of unclear origin is needed.
//!
//! All songs are in the normal form of the server: string 1 is the top line of the tablature, and
//! tempo changes are in the measure headers. The integration tests include this file as well, so
//! it only uses `guitarpro`.

use std::io::{Cursor, Read, Write};

use guitarpro::audio::midi::MidiChannel;
use guitarpro::edit::chords::{ChordSpec, Shape, build_chord};
use guitarpro::model::legacy::beat::{BeatStroke, Hairpin, Legato};
use guitarpro::model::legacy::effects::{
    BendEffect, BendPoint, GraceEffect, HarmonicEffect, TremoloPickingEffect, TrillEffect,
};
use guitarpro::model::legacy::headers::Marker;
use guitarpro::model::legacy::key_signature::Duration;
use guitarpro::model::legacy::mix_table::{MixTableChange, MixTableItem, WahEffect};
use guitarpro::{
    Beat, BeatStatus, BeatStrokeDirection, BendType, DirectionSign, Fingering,
    GraceEffectTransition, HarmonicType, KeySignature, Measure, MeasureHeader, Note, NoteType,
    Octave, SlapEffect, SlideType, Song, TimeSignature, Track, TripletFeel, Voice,
};

/// Ticks of a quarter note.
const QUARTER: i64 = 960;

pub(crate) const GUITAR: [i8; 6] = [64, 59, 55, 50, 45, 40];
pub(crate) const BASS: [i8; 4] = [43, 38, 33, 28];

pub(crate) type Bar = Vec<Beat>;

pub(crate) fn note(string: i8, fret: i16) -> Note {
    Note {
        value: fret,
        string,
        kind: NoteType::Normal,
        ..Note::default()
    }
}

pub(crate) fn beat(duration: u16, notes: Vec<Note>) -> Beat {
    Beat {
        status: if notes.is_empty() {
            BeatStatus::Rest
        } else {
            BeatStatus::Normal
        },
        notes,
        duration: length(duration),
        ..Beat::default()
    }
}

/// A beat with plain notes, given as string and fret.
pub(crate) fn frets(duration: u16, notes: &[(i8, i16)]) -> Beat {
    beat(
        duration,
        notes
            .iter()
            .map(|&(string, fret)| note(string, fret))
            .collect(),
    )
}

pub(crate) fn rest(duration: u16) -> Beat {
    beat(duration, Vec::new())
}

fn length(value: u16) -> Duration {
    Duration {
        value,
        ..Duration::default()
    }
}

/// A track with one bar of beats per measure. `program` is its General MIDI instrument.
pub(crate) fn track(name: &str, tuning: &[i8], program: i32, bars: Vec<Bar>) -> Track {
    Track {
        name: name.to_owned(),
        strings: (1..).zip(tuning.iter().copied()).collect(),
        fret_count: 24,
        color: 0xff0000,
        midi_program_gpif: Some(program),
        measures: bars
            .into_iter()
            .map(|beats| Measure {
                voices: vec![Voice {
                    beats,
                    ..Voice::default()
                }],
                ..Measure::default()
            })
            .collect(),
        ..Track::default()
    }
}

/// A drum track; the "fret" of its notes is the General MIDI percussion key.
pub(crate) fn drums(bars: Vec<Bar>) -> Track {
    Track {
        percussion_track: true,
        ..track("Drums", &[0; 6], 0, bars)
    }
}

pub(crate) fn header(numerator: i8, denominator: u16) -> MeasureHeader {
    MeasureHeader {
        time_signature: TimeSignature {
            numerator,
            denominator: length(denominator),
            beams: match (numerator, denominator) {
                (3, 4) => vec![2, 2, 2, 0],
                _ => vec![2, 2, 2, 2],
            },
        },
        ..MeasureHeader::default()
    }
}

/// Ticks of a beat; a beat of grace notes takes no time.
fn ticks(beat: &Beat) -> i64 {
    let is_grace = |note: &Note| {
        note.effect
            .grace
            .as_ref()
            .is_some_and(|grace| grace.duration == 0)
    };
    if beat.status == BeatStatus::Empty || beat.notes.first().is_some_and(is_grace) {
        return 0;
    }
    let duration = &beat.duration;
    let mut ticks = 4 * QUARTER / i64::from(duration.value);
    if duration.dotted {
        ticks = ticks * 3 / 2;
    } else if duration.double_dotted {
        ticks = ticks * 7 / 4;
    }
    ticks * i64::from(duration.tuplet_times) / i64::from(duration.tuplet_enters)
}

/// Puts tracks and headers together and fills in numbers, positions and MIDI channels.
pub(crate) fn song(title: &str, mut headers: Vec<MeasureHeader>, mut tracks: Vec<Track>) -> Song {
    let mut channels: Vec<MidiChannel> = (0..64u8)
        .map(|channel| MidiChannel {
            channel,
            effect_channel: channel,
            ..MidiChannel::default()
        })
        .collect();
    let mut start = QUARTER;
    for (number, header) in (1..).zip(&mut headers) {
        header.number = number;
        header.start = start;
        start += i64::from(header.time_signature.numerator) * 4 * QUARTER
            / i64::from(header.time_signature.denominator.value);
    }
    let mut free = (0..9).step_by(2);
    for (index, track) in tracks.iter_mut().enumerate() {
        assert_eq!(track.measures.len(), headers.len(), "{}", track.name);
        track.number = index as i32 + 1;
        track.channel_index = if track.percussion_track {
            9
        } else {
            free.next().unwrap()
        };
        let channel = &mut channels[track.channel_index];
        channel.instrument = track.midi_program_gpif.unwrap();
        if !track.percussion_track {
            channel.effect_channel += 1;
        }
        for (bar, (measure, header)) in track.measures.iter_mut().zip(&headers).enumerate() {
            measure.number = bar + 1;
            measure.start = header.start;
            measure.track_index = index;
            measure.header_index = bar;
            measure.time_signature = header.time_signature.clone();
            measure.key_signature = header.key_signature.clone();
            for voice in &mut measure.voices {
                voice.measure_index = bar as i16;
                // The crate counts the positions of beats from the start of their measure.
                let mut start = QUARTER;
                for beat in &mut voice.beats {
                    beat.start = Some(start);
                    start += ticks(beat);
                }
            }
        }
    }
    Song {
        name: title.to_owned(),
        artist: "The Testers".to_owned(),
        tempo: 120,
        measure_headers: headers,
        channels,
        tracks,
        ..Song::default()
    }
}

/// Guitar, bass and drums in 8 measures: 4/4 in C major, and from measure 5 on 3/4 in G major.
pub(crate) fn band() -> Song {
    let mut headers: Vec<_> = (0..8)
        .map(|bar| if bar < 4 { header(4, 4) } else { header(3, 4) })
        .collect();
    for header in &mut headers[4..] {
        header.key_signature.key = 1;
    }
    let beats = |bar: usize| if bar < 4 { 4 } else { 3 };
    let guitar = (0..8).map(|bar| {
        (0..beats(bar))
            .map(|at| frets(4, &[(1 + (at % 3) as i8, (bar + at) as i16), (6, 3)]))
            .collect()
    });
    let bass = (0..8).map(|bar| {
        (0..2 * beats(bar))
            .map(|at| frets(8, &[(4, (bar + at % 2) as i16)]))
            .collect()
    });
    let drum = (0..8).map(|bar| {
        (0..beats(bar))
            .map(|at| frets(4, &[(1, 42), (2, if at % 2 == 0 { 36 } else { 38 })]))
            .collect()
    });
    song(
        "Band",
        headers,
        vec![
            track("Guitar", &GUITAR, 27, guitar.collect()),
            track("Bass", &BASS, 33, bass.collect()),
            drums(drum.collect()),
        ],
    )
}

fn plain_headers(count: usize) -> Vec<MeasureHeader> {
    vec![header(4, 4); count]
}

/// A tempo change for a beat within a measure.
pub(crate) fn tempo_change(tempo: u8) -> Option<MixTableChange> {
    Some(MixTableChange {
        tempo: Some(MixTableItem {
            value: tempo,
            all_tracks: true,
            ..MixTableItem::default()
        }),
        ..MixTableChange::default()
    })
}

fn mix_item(value: u8) -> Option<MixTableItem> {
    Some(MixTableItem {
        value,
        ..MixTableItem::default()
    })
}

fn curve(kind: BendType, points: &[(u8, i8)]) -> BendEffect {
    BendEffect {
        kind,
        value: points
            .iter()
            .map(|point| i16::from(point.1) * 25)
            .max()
            .unwrap_or(0),
        points: points
            .iter()
            .map(|&(position, value)| BendPoint {
                position,
                value,
                vibrato: false,
            })
            .collect(),
        ..BendEffect::default()
    }
}

/// Every attribute of a beat once, on a guitar with string 1 at fret 5. The name says which one is
/// on which beat, in order.
pub(crate) fn beat_attributes() -> (Song, Vec<&'static str>) {
    let plain = || frets(4, &[(1, 5)]);
    let with = |change: &dyn Fn(&mut Beat)| {
        let mut beat = plain();
        change(&mut beat);
        beat
    };
    let mix =
        |change: MixTableChange| with(&|beat| beat.effect.mix_table_change = Some(change.clone()));
    let mut beats: Vec<(&'static str, Beat)> = vec![
        // 1.5 + 0.5 + 1.75 + 0.25 quarters
        ("dotted", with(&|beat| beat.duration.dotted = true)),
        ("eighth", frets(8, &[(1, 5)])),
        (
            "double dotted",
            with(&|beat| beat.duration.double_dotted = true),
        ),
        ("sixteenth", frets(16, &[(1, 5)])),
    ];
    // Three triplet eighths take one quarter.
    beats.extend((0..3).map(|_| {
        let mut beat = frets(8, &[(1, 5)]);
        beat.duration.tuplet_enters = 3;
        beat.duration.tuplet_times = 2;
        ("triplet", beat)
    }));
    beats.extend([
        ("rest", rest(4)),
        ("half", frets(2, &[(1, 5)])),
        ("text", with(&|beat| beat.text = "slowly".to_owned())),
        (
            "stroke down",
            with(&|beat| {
                beat.effect.stroke = BeatStroke {
                    direction: BeatStrokeDirection::Down,
                    value: 16,
                    swap: false,
                }
            }),
        ),
        (
            "arpeggio",
            with(&|beat| beat.effect.arpeggio = BeatStrokeDirection::Up),
        ),
        (
            "pick stroke",
            with(&|beat| beat.effect.pick_stroke = BeatStrokeDirection::Up),
        ),
        ("rasgueado", with(&|beat| beat.effect.has_rasgueado = true)),
        ("fade in", with(&|beat| beat.effect.fade_in = true)),
        ("vibrato", with(&|beat| beat.effect.vibrato = true)),
        (
            "tapping",
            with(&|beat| beat.effect.slap_effect = SlapEffect::Tapping),
        ),
        (
            "slapping",
            with(&|beat| beat.effect.slap_effect = SlapEffect::Slapping),
        ),
        (
            "popping",
            with(&|beat| beat.effect.slap_effect = SlapEffect::Popping),
        ),
        (
            "tremolo bar",
            with(&|beat| {
                beat.effect.tremolo_bar = Some(curve(BendType::Dip, &[(0, 0), (6, -4), (12, 0)]))
            }),
        ),
        ("octave", with(&|beat| beat.octave = Octave::Ottava)),
        (
            "crescendo",
            with(&|beat| beat.hairpin = Some(Hairpin::Crescendo)),
        ),
        (
            "decrescendo",
            with(&|beat| beat.hairpin = Some(Hairpin::Decrescendo)),
        ),
        (
            "slur start",
            with(&|beat| {
                beat.legato = Legato {
                    origin: true,
                    destination: false,
                }
            }),
        ),
        (
            "slur end",
            with(&|beat| {
                beat.legato = Legato {
                    origin: false,
                    destination: true,
                }
            }),
        ),
        (
            "syllable",
            with(&|beat| beat.lyrics = ["la", "", "", "", ""].map(str::to_owned).to_vec()),
        ),
        (
            "chord",
            with(&|beat| {
                beat.effect.chord = Some(guitarpro::Chord {
                    name: "Am".to_owned(),
                    length: 6,
                    ..guitarpro::Chord::default()
                })
            }),
        ),
        (
            "tempo",
            mix(MixTableChange {
                tempo: Some(MixTableItem {
                    value: 90,
                    all_tracks: true,
                    ..MixTableItem::default()
                }),
                ..MixTableChange::default()
            }),
        ),
        (
            "instrument",
            mix(MixTableChange {
                instrument: mix_item(30),
                ..MixTableChange::default()
            }),
        ),
        (
            "mixer",
            mix(MixTableChange {
                volume: Some(MixTableItem {
                    value: 8,
                    duration: 2,
                    all_tracks: false,
                }),
                balance: mix_item(4),
                chorus: mix_item(3),
                reverb: mix_item(5),
                phaser: mix_item(1),
                tremolo: mix_item(2),
                wah: Some(WahEffect {
                    value: 50,
                    display: true,
                }),
                ..MixTableChange::default()
            }),
        ),
    ]);
    let names = beats.iter().map(|(name, _)| *name).collect();
    let bars = bars(beats.into_iter().map(|(_, beat)| beat));
    let count = bars.len();
    let song = song(
        "Beats",
        plain_headers(count),
        vec![track("Guitar", &GUITAR, 25, bars)],
    );
    (song, names)
}

/// Splits beats into 4/4 bars and fills the last one with rests.
fn bars(beats: impl IntoIterator<Item = Beat>) -> Vec<Bar> {
    let mut bars = vec![Bar::new()];
    let mut filled = 0;
    for beat in beats {
        if filled == 4 * QUARTER {
            bars.push(Bar::new());
            filled = 0;
        }
        filled += ticks(&beat);
        assert!(filled <= 4 * QUARTER, "a beat crosses the end of a bar");
        bars.last_mut().unwrap().push(beat);
    }
    while filled < 4 * QUARTER {
        bars.last_mut().unwrap().push(rest(4));
        filled += QUARTER;
    }
    bars
}

/// Every attribute of a note once, each on a quarter note on string 2 at fret 7.
pub(crate) fn note_attributes() -> (Song, Vec<&'static str>) {
    let with = |change: &dyn Fn(&mut Note)| {
        let mut note = note(2, 7);
        change(&mut note);
        note
    };
    let harmonic = |kind: HarmonicType, fret: Option<i8>| {
        with(&|note| {
            note.effect.harmonic = Some(HarmonicEffect {
                kind: kind.clone(),
                fret,
                ..HarmonicEffect::default()
            })
        })
    };
    let slide = |kind: SlideType| with(&|note| note.effect.slides = vec![kind.clone()]);
    let notes: Vec<(&'static str, Note)> = vec![
        ("plain", note(2, 7)),
        ("tie", with(&|note| note.kind = NoteType::Tie)),
        ("dead", with(&|note| note.kind = NoteType::Dead)),
        ("ghost", with(&|note| note.effect.ghost_note = true)),
        ("accent", with(&|note| note.effect.accentuated_note = true)),
        (
            "heavy accent",
            with(&|note| note.effect.heavy_accentuated_note = true),
        ),
        ("pianissimo", with(&|note| note.velocity = 31)),
        ("let ring", with(&|note| note.effect.let_ring = true)),
        ("palm mute", with(&|note| note.effect.palm_mute = true)),
        ("staccato", with(&|note| note.effect.staccato = true)),
        ("vibrato", with(&|note| note.effect.vibrato = true)),
        ("hammer", with(&|note| note.effect.hammer = true)),
        ("slide in from below", slide(SlideType::IntoFromBelow)),
        ("slide in from above", slide(SlideType::IntoFromAbove)),
        ("shift slide", slide(SlideType::ShiftSlideTo)),
        ("legato slide", slide(SlideType::LegatoSlideTo)),
        ("slide out down", slide(SlideType::OutDownwards)),
        ("slide out up", slide(SlideType::OutUpWards)),
        (
            "bend",
            with(&|note| {
                note.effect.bend = Some(curve(BendType::BendRelease, &[(0, 0), (6, 4), (12, 0)]))
            }),
        ),
        ("natural harmonic", harmonic(HarmonicType::Natural, None)),
        (
            "artificial harmonic",
            harmonic(HarmonicType::Artificial, Some(12)),
        ),
        ("tapped harmonic", harmonic(HarmonicType::Tapped, Some(19))),
        ("pinch harmonic", harmonic(HarmonicType::Pinch, None)),
        ("semi harmonic", harmonic(HarmonicType::Semi, None)),
        (
            "grace",
            with(&|note| {
                note.effect.grace = Some(GraceEffect {
                    duration: 32,
                    fret: 5,
                    transition: GraceEffectTransition::Hammer,
                    ..GraceEffect::default()
                })
            }),
        ),
        (
            "trill",
            with(&|note| {
                note.effect.trill = Some(TrillEffect {
                    fret: 9,
                    duration: length(32),
                })
            }),
        ),
        (
            "tremolo picking",
            with(&|note| {
                note.effect.tremolo_picking = Some(TremoloPickingEffect {
                    duration: length(16),
                })
            }),
        ),
        (
            "left finger",
            with(&|note| note.effect.left_hand_finger = Fingering::Annular),
        ),
        (
            "right finger",
            with(&|note| note.effect.right_hand_finger = Fingering::Thumb),
        ),
        (
            "ornament",
            with(&|note| note.effect.ornament = Some("Turn".to_owned())),
        ),
    ];
    let names = notes.iter().map(|(name, _)| *name).collect();
    let bars = bars(notes.into_iter().map(|(_, note)| beat(4, vec![note])));
    let count = bars.len();
    let song = song(
        "Notes",
        plain_headers(count),
        vec![track("Guitar", &GUITAR, 25, bars)],
    );
    (song, names)
}

/// A bar of quarter notes on string 3, different for each `seed`.
pub(crate) fn melody(seed: i16) -> Bar {
    (0..4)
        .map(|at| frets(4, &[(3, (seed * 3 + at * 2) % 12)]))
        .collect()
}

/// 8 measures at 120, and 90 from measure 3, 150 from measure 5 and 100 from measure 8.
pub(crate) fn tempo_changes() -> Song {
    let mut headers = plain_headers(8);
    for (measure, tempo) in [(3, 90), (5, 150), (8, 100)] {
        headers[measure - 1].tempo = tempo;
    }
    song(
        "Tempo",
        headers,
        vec![track("Guitar", &GUITAR, 25, (0..8).map(melody).collect())],
    )
}

/// 8 measures: marker in 1, repeat from 2 to 4 with a second ending in 5, segno in 6, D.S. in 8.
pub(crate) fn repeats() -> Song {
    let mut headers = plain_headers(8);
    headers[0].marker = Some(Marker {
        title: "Intro".to_owned(),
        color: 0xff0000,
    });
    headers[0].triplet_feel = TripletFeel::Eighth;
    headers[1].repeat_open = true;
    headers[3].repeat_close = 1;
    headers[3].repeat_alternative = 1;
    headers[4].repeat_alternative = 2;
    headers[5].directions = vec![DirectionSign::Segno];
    headers[7].directions = vec![DirectionSign::DaSegno];
    headers[7].double_bar = true;
    song(
        "Repeats",
        headers,
        vec![track("Guitar", &GUITAR, 25, (0..8).map(melody).collect())],
    )
}

/// Measures 2 and 3 repeat measure 1; measures 6 and 7 repeat measures 4 and 5.
pub(crate) fn simile_marks() -> Song {
    let mut bars: Vec<Bar> = [1, 1, 1, 2, 3, 2, 3, 4].into_iter().map(melody).collect();
    for bar in [1, 2, 5, 6] {
        bars[bar] = Vec::new();
    }
    let mut song = song(
        "Simile",
        plain_headers(8),
        vec![track("Guitar", &GUITAR, 25, bars)],
    );
    for (bar, mark) in [
        (1, "Simple"),
        (2, "Simple"),
        (5, "FirstOfDouble"),
        (6, "SecondOfDouble"),
    ] {
        song.tracks[0].measures[bar].simile_mark = Some(mark.to_owned());
    }
    song
}

/// 4 measures with the words "Hel-lo world" on the first three beats of measure 2.
pub(crate) fn lyrics() -> Song {
    let mut song = song(
        "Lyrics",
        plain_headers(4),
        vec![track("Voice", &GUITAR, 25, (0..4).map(melody).collect())],
    );
    song.tracks[0].lyrics = vec![(0, 2, "Hel-lo world".to_owned())];
    let beats = &mut song.tracks[0].measures[1].voices[0].beats;
    for (beat, syllable) in beats.iter_mut().zip(["Hel-", "lo", "world"]) {
        beat.lyrics = [syllable, "", "", "", ""].map(str::to_owned).to_vec();
    }
    song
}

/// Frets of common chords from string 6 to string 1; -1 is not played.
pub(crate) const CHORDS: [(&str, [i8; 6]); 4] = [
    ("Am", [-1, 0, 2, 2, 1, 0]),
    ("F", [1, 3, 3, 2, 1, 1]),
    ("C", [-1, 3, 2, 0, 1, 0]),
    ("G", [3, 2, 0, 0, 0, 3]),
];

/// The notes of a chord of [`CHORDS`].
pub(crate) fn strum(duration: u16, name: &str) -> Beat {
    let (_, shape) = CHORDS.iter().find(|chord| chord.0 == name).unwrap();
    let notes = (1..=6).rev().zip(shape).filter(|(_, fret)| **fret >= 0);
    beat(
        duration,
        notes
            .map(|(string, &fret)| note(string, i16::from(fret)))
            .collect(),
    )
}

/// 4 measures with Am, F, C and G, with a name and a diagram on the first beat of each measure.
pub(crate) fn chords() -> Song {
    let bars = CHORDS
        .iter()
        .map(|(name, _)| vec![strum(2, name), strum(2, name)])
        .collect();
    let mut song = song(
        "Chords",
        plain_headers(4),
        vec![track("Guitar", &GUITAR, 25, bars)],
    );
    for (bar, (name, shape)) in CHORDS.iter().enumerate() {
        let shape = Shape {
            frets: shape.iter().rev().copied().collect(),
            first_fret: 1,
        };
        let spec = ChordSpec::parse(name).unwrap();
        let chord = build_chord(&spec, &song.tracks[0], Some(&shape)).unwrap();
        song.tracks[0].measures[bar].voices[0].beats[0].effect.chord = Some(chord);
    }
    song
}

/// Key of a song in tests that need another one than C major.
pub(crate) fn key(key: i8, is_minor: bool) -> KeySignature {
    KeySignature { key, is_minor }
}

/// The bytes of a `.gp` file with a backing track and two sync points.
pub(crate) fn with_backing_track() -> Vec<u8> {
    let score = band().write_gp().unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(score)).unwrap();
    let mut score = String::new();
    let mut entry = archive.by_name("Content/score.gpif").unwrap();
    entry.read_to_string(&mut score).unwrap();
    let sync_point = |bar: u32, pass: u32, tempo: f64, frame: u32| {
        format!(
            "<Automation><Type>SyncPoint</Type><Linear>false</Linear><Bar>{bar}</Bar>\
             <Position>0</Position><Visible>true</Visible><Value><BarIndex>{bar}</BarIndex>\
             <BarOccurrence>{pass}</BarOccurrence><ModifiedTempo>{tempo}</ModifiedTempo>\
             <OriginalTempo>120</OriginalTempo><FrameOffset>{frame}</FrameOffset></Value></Automation>"
        )
    };
    let points = sync_point(0, 0, 120.0, 0) + &sync_point(2, 1, 118.5, 44100);
    assert!(score.contains("</Automations>"));
    let score = score.replacen("</Automations>", &format!("{points}</Automations>"), 1);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, content) in [
        ("VERSION", b"7.0".as_slice()),
        ("Content/score.gpif", score.as_bytes()),
        ("Content/BinaryStylesheet", b"style"),
        ("Content/PartConfiguration", b"parts"),
        ("Content/LayoutConfiguration", b"layout"),
        ("Content/Assets/track.mp3", &[7; 1000]),
    ] {
        writer.start_file(name, options).unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Every song of this module.
pub(crate) fn all() -> Vec<Song> {
    vec![
        band(),
        beat_attributes().0,
        note_attributes().0,
        tempo_changes(),
        repeats(),
        simile_marks(),
        lyrics(),
        chords(),
    ]
}
