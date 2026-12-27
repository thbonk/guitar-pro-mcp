//
//   write.rs
//   guitar_pro_mcp::domain::music::write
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

//! From the compact form to the crate's beats and notes.

use std::ops::RangeInclusive;

use guitarpro::edit::chords::{ChordSpec, build_chord};
use guitarpro::model::legacy::beat::{BeatStroke, Hairpin, Legato};
use guitarpro::model::legacy::effects::{
    BEND_EFFECT_MAX_POSITION, BendEffect, BendPoint, GraceEffect, HarmonicEffect, MIN_VELOCITY,
    TremoloPickingEffect, TrillEffect, VELOCITY_INCREMENT,
};
use guitarpro::model::legacy::enums::BendType;
use guitarpro::model::legacy::key_signature::Duration;
use guitarpro::model::legacy::mix_table::{MixTableChange, MixTableItem, WahEffect};
use guitarpro::{
    Beat, BeatStatus, BeatStrokeDirection, Chord, Fingering, GraceEffectTransition, HarmonicType,
    Note, NoteType, Octave, SlapEffect, SlideType, Track,
};

use super::super::create::MAX_FRETS;
use super::super::names::{Instrument, parse_instrument, percussion_name};
use super::read::{
    CENTS_PER_QUARTER_TONE, DEFAULT_GRACE_DURATION, DEFAULT_TRILL_SPEED, read_beat, read_note,
    syllables,
};
use super::{
    Accent, BeatForm, Change, CurvePoint, Direction, Dynamic, Finger, GraceBeat, GraceNote,
    HairpinForm, Harmonic, HarmonicKind, NoteForm, OctaveShift, Slide, Stroke, Technique,
    Transition, Tuplet,
};

/// `notes` in the time of `in_time_of` as Guitar Pro 3 to 5 can store them.
const TUPLETS: [(u8, u8); 10] = [
    (1, 1),
    (3, 2),
    (5, 4),
    (6, 4),
    (7, 4),
    (9, 8),
    (10, 8),
    (11, 8),
    (12, 8),
    (13, 8),
];
const ORNAMENTS: [&str; 4] = ["Turn", "InvertedTurn", "UpperMordent", "LowerMordent"];
const DEFAULT_STROKE_SPEED: u16 = 16;
/// Lines of lyrics that a beat holds.
const LYRIC_LINES: usize = 5;
/// The highest value of volume, pan and effects in a change within a measure.
const MAX_CHANGE_LEVEL: u8 = 16;
/// The furthest that a bend or the tremolo bar goes.
const MAX_QUARTER_TONES: i8 = 48;

/// Writes a beat for a track. What the form does not show is taken over from `old`, the beat that
/// was in this place, so writing back what was read changes nothing.
///
/// # Errors
///
/// Fails with the reason if a value is out of range or does not suit the track.
pub(crate) fn write_beat(
    form: &BeatForm,
    old: Option<&Beat>,
    track: &Track,
) -> Result<Beat, String> {
    let percussion = track.percussion_track;
    let mut beat = old.cloned().unwrap_or_default();
    let before = read_beat(&beat, percussion);
    let form = normalize(form, percussion);
    if old.is_some() && before == form {
        return Ok(beat);
    }
    if form.empty && !form.notes.is_empty() {
        return Err("an empty place cannot have notes".to_owned());
    }
    if form.grace.is_some() && form.notes.is_empty() {
        return Err("a grace beat needs notes".to_owned());
    }
    beat.status = if form.empty {
        BeatStatus::Empty
    } else if form.notes.is_empty() {
        BeatStatus::Rest
    } else {
        BeatStatus::Normal
    };
    write_duration(&form, &before, &mut beat.duration)?;
    beat.notes = write_notes(&form.notes, &beat.notes, track)?;
    write_grace_beat(form.grace, &mut beat.notes)?;
    write_effects(&form, &before, &mut beat, track)?;
    Ok(beat)
}

/// The form without what is only shown in results and without values that are the usual ones.
pub(crate) fn normalize(form: &BeatForm, percussion: bool) -> BeatForm {
    let mut form = form.clone();
    form.tuplet = form
        .tuplet
        .filter(|tuplet| tuplet.notes != tuplet.in_time_of);
    form.text = form.text.filter(|text| !text.is_empty());

    form.syllables = syllables(&form.syllables);
    form.change = form.change.filter(|change| *change != Change::default());
    for note in &mut form.notes {
        note.pitch = None;
        note.name = note
            .percussion
            .filter(|_| percussion)
            .and_then(percussion_name)
            .map(str::to_owned);
        note.dynamic = unusual(note.dynamic, Dynamic::F);
        if let Some(grace) = &mut note.grace {
            grace.duration = unusual(grace.duration, DEFAULT_GRACE_DURATION);
            grace.dynamic = unusual(grace.dynamic, Dynamic::F);
        }
        if let Some(trill) = &mut note.trill {
            trill.speed = unusual(trill.speed, DEFAULT_TRILL_SPEED);
        }
    }
    form
}

fn unusual<T: PartialEq>(value: Option<T>, usual: T) -> Option<T> {
    value.filter(|value| *value != usual)
}

fn write_duration(
    form: &BeatForm,
    before: &BeatForm,
    duration: &mut Duration,
) -> Result<(), String> {
    if (form.duration, form.dots, form.tuplet) == (before.duration, before.dots, before.tuplet) {
        return Ok(());
    }
    check_one_of("duration", form.duration, &[1, 2, 4, 8, 16, 32, 64, 128])?;
    check_range("dots", form.dots, 0..=2)?;
    let (notes, in_time_of) = match form.tuplet {
        None => (1, 1),
        Some(Tuplet { notes, in_time_of }) => (notes, in_time_of),
    };
    if !TUPLETS.contains(&(notes, in_time_of)) {
        let known = TUPLETS[1..].iter();
        let known: Vec<_> = known
            .map(|(notes, time)| format!("{notes} in the time of {time}"))
            .collect();
        return Err(format!(
            "there is no such tuplet; possible are {}",
            known.join(", ")
        ));
    }
    *duration = Duration {
        value: form.duration,
        dotted: form.dots == 1,
        double_dotted: form.dots == 2,
        tuplet_enters: notes,
        tuplet_times: in_time_of,
        ..duration.clone()
    };
    Ok(())
}

fn write_notes(forms: &[NoteForm], old: &[Note], track: &Track) -> Result<Vec<Note>, String> {
    let percussion = track.percussion_track;
    let lines = track.strings.len();
    if percussion && forms.len() > lines {
        return Err(format!("a beat can have at most {lines} percussion notes"));
    }
    let mut notes: Vec<Note> = Vec::with_capacity(forms.len());
    for form in forms {
        let same = |note: &&Note| {
            if percussion {
                form.percussion == Some(note.value)
            } else {
                form.string == Some(note.string)
            }
        };
        let note = write_note(form, old.iter().find(same), track)?;
        let twice = |other: &Note| {
            if percussion {
                other.value == note.value
            } else {
                other.string == note.string
            }
        };
        if notes.iter().any(twice) {
            return Err(if percussion {
                format!("the percussion key {} is there twice", note.value)
            } else {
                format!("string {} has two notes", note.string)
            });
        }
        notes.push(note);
    }
    // Which line a new percussion note is on does not matter, but each needs its own.
    for index in 0..notes.len() {
        if notes[index].string == 0 {
            let free = (1..=i8::MAX).find(|line| notes.iter().all(|note| note.string != *line));
            notes[index].string = free.unwrap_or(1);
        }
    }
    Ok(notes)
}

fn write_note(form: &NoteForm, old: Option<&Note>, track: &Track) -> Result<Note, String> {
    let percussion = track.percussion_track;
    let mut note = old.cloned().unwrap_or_else(|| Note {
        kind: NoteType::Normal,
        ..Note::default()
    });
    let before = read_note(&note, percussion);
    if old.is_some() && before == *form {
        return Ok(note);
    }
    write_place(form, &before, &mut note, track)?;
    let place = if percussion {
        format!("percussion key {}", note.value)
    } else {
        format!("string {}", note.string)
    };
    write_note_effects(form, &before, &mut note, track)
        .map_err(|reason| format!("{place}: {reason}"))?;
    Ok(note)
}

/// Writes string and fret, or the percussion key.
fn write_place(
    form: &NoteForm,
    before: &NoteForm,
    note: &mut Note,
    track: &Track,
) -> Result<(), String> {
    if track.percussion_track {
        let Some(key) = form
            .percussion
            .filter(|_| form.string.is_none() && form.fret.is_none())
        else {
            return Err(
                "a note of a percussion track needs percussion, such as 36, and no string or fret"
                    .to_owned(),
            );
        };
        if form.percussion != before.percussion {
            check_range("percussion", key, 0..=127)?;
        }
        note.value = key;
        return Ok(());
    }
    if form.percussion.is_some() {
        return Err("percussion is only possible in a percussion track".to_owned());
    }
    let (Some(string), Some(fret)) = (form.string, form.fret) else {
        return Err("a note needs string and fret".to_owned());
    };
    if form.string != before.string {
        let count = track.strings.len();
        if !usize::try_from(string).is_ok_and(|string| (1..=count).contains(&string)) {
            return Err(format!(
                "string {string} does not exist; strings 1 to {count} are valid"
            ));
        }
    }
    if form.fret != before.fret {
        let last = i16::from(last_fret(track));
        if !(0..=last).contains(&fret) {
            return Err(format!(
                "fret {fret} does not exist on string {string}; frets 0 to {last} are valid"
            ));
        }
    }
    (note.string, note.value) = (string, fret);
    Ok(())
}

/// Some files do not state the number of frets.
fn last_fret(track: &Track) -> u8 {
    match track.fret_count {
        0 => MAX_FRETS,
        count => count,
    }
}

fn write_note_effects(
    form: &NoteForm,
    before: &NoteForm,
    note: &mut Note,
    track: &Track,
) -> Result<(), String> {
    let check_fret =
        |name: &str, fret: i8| check_range(name, i16::from(fret), 0..=i16::from(last_fret(track)));
    if (form.tie, form.dead) != (before.tie, before.dead) {
        note.kind = match (form.tie, form.dead) {
            (true, true) => return Err("a tie cannot be a dead note".to_owned()),
            (true, false) => NoteType::Tie,
            (false, true) => NoteType::Dead,
            (false, false) => NoteType::Normal,
        };
    }
    if form.dynamic != before.dynamic {
        note.velocity = velocity(form.dynamic);
    }
    let effect = &mut note.effect;
    effect.ghost_note = form.ghost;
    if form.accent != before.accent {
        effect.accentuated_note = form.accent == Some(Accent::Normal);
        effect.heavy_accentuated_note = form.accent == Some(Accent::Heavy);
    }
    effect.let_ring = form.let_ring;
    effect.palm_mute = form.palm_mute;
    effect.staccato = form.staccato;
    effect.vibrato = form.vibrato;
    effect.hammer = form.hammer;
    if form.slides != before.slides {
        effect.slides = form.slides.iter().map(slide).collect();
    }
    if form.bend != before.bend {
        if form.bend.iter().any(|point| point.quarter_tones < 0) {
            return Err("a bend cannot go below the note".to_owned());
        }
        effect.bend = curve("bend", &form.bend)?;
    }
    if form.harmonic != before.harmonic {
        effect.harmonic = form
            .harmonic
            .map(|form| harmonic(form, effect.harmonic.as_ref()));
    }
    if form.grace != before.grace {
        effect.grace = match &form.grace {
            None => None,
            Some(grace) => {
                check_fret("the fret of the grace note", grace.fret)?;
                Some(grace_effect(grace)?)
            }
        };
    }
    if form.trill != before.trill {
        effect.trill = match form.trill {
            None => None,
            Some(trill) => {
                check_fret("the fret of the trill", trill.fret)?;
                let speed = trill.speed.unwrap_or(DEFAULT_TRILL_SPEED);
                check_one_of("the speed of the trill", speed, &[16, 32, 64])?;
                Some(TrillEffect {
                    fret: trill.fret,
                    duration: plain_duration(speed),
                })
            }
        };
    }
    if form.tremolo_picking != before.tremolo_picking {
        effect.tremolo_picking = match form.tremolo_picking {
            None => None,
            Some(value) => {
                check_one_of("tremolo_picking", value, &[8, 16, 32])?;
                Some(TremoloPickingEffect {
                    duration: plain_duration(value),
                })
            }
        };
    }
    if form.left_finger != before.left_finger {
        effect.left_hand_finger = fingering(form.left_finger);
    }
    if form.right_finger != before.right_finger {
        effect.right_hand_finger = fingering(form.right_finger);
    }
    if form.ornament != before.ornament {
        if let Some(name) = &form.ornament
            && !ORNAMENTS.contains(&name.as_str())
        {
            return Err(format!(
                "there is no ornament \"{name}\"; possible are {}",
                ORNAMENTS.join(", ")
            ));
        }
        effect.ornament.clone_from(&form.ornament);
    }
    Ok(())
}

/// Marks the notes of a grace beat, or removes the marks.
fn write_grace_beat(grace: Option<GraceBeat>, notes: &mut [Note]) -> Result<(), String> {
    for note in notes {
        let old = note.effect.grace.take();
        let is_mark = |grace: &GraceEffect| grace.duration == 0;
        note.effect.grace = match (grace, old) {
            (None, old) => old.filter(|old| !is_mark(old)),
            (Some(_), Some(old)) if !is_mark(&old) => {
                return Err("a note of a grace beat cannot have a grace note itself".to_owned());
            }
            (Some(form), old) => Some(GraceEffect {
                duration: 0,
                fret: i8::try_from(note.value).unwrap_or(i8::MAX),
                is_on_beat: form == GraceBeat::OnBeat,
                ..old.unwrap_or_default()
            }),
        };
    }
    Ok(())
}

fn write_effects(
    form: &BeatForm,
    before: &BeatForm,
    beat: &mut Beat,
    track: &Track,
) -> Result<(), String> {
    if form.text != before.text {
        beat.text = form.text.clone().unwrap_or_default();
    }
    if form.syllables != before.syllables {
        if form.syllables.len() > LYRIC_LINES {
            return Err(format!("a beat has at most {LYRIC_LINES} lines of lyrics"));
        }
        beat.lyrics.clone_from(&form.syllables);
        if !beat.lyrics.is_empty() {
            beat.lyrics.resize(LYRIC_LINES, String::new());
        }
    }
    beat.octave = match form.octave {
        None => Octave::None,
        Some(OctaveShift::Up) => Octave::Ottava,
        Some(OctaveShift::TwoUp) => Octave::Quindicesima,
        Some(OctaveShift::Down) => Octave::OttavaBassa,
        Some(OctaveShift::TwoDown) => Octave::QuindicesimaBassa,
    };
    beat.hairpin = form.hairpin.map(|hairpin| match hairpin {
        HairpinForm::Crescendo => Hairpin::Crescendo,
        HairpinForm::Decrescendo => Hairpin::Decrescendo,
    });
    beat.legato = Legato {
        origin: form.slur_start,
        destination: form.slur_end,
    };
    let effect = &mut beat.effect;
    if form.chord != before.chord {
        // An unnamed chord can only be kept, with its diagram.
        let name = form.chord.as_deref();
        let name = name.filter(|name| !name.trim().is_empty());
        effect.chord = name.map(|name| chord(name, track));
    }
    if form.stroke != before.stroke {
        effect.stroke = match form.stroke {
            None => BeatStroke::default(),
            Some(Stroke { direction, speed }) => {
                let speed = speed.unwrap_or(DEFAULT_STROKE_SPEED);
                check_one_of("the speed of the stroke", speed, &[4, 8, 16, 32, 64, 128])?;
                BeatStroke {
                    direction: stroke_direction(Some(direction)),
                    value: speed,
                    ..effect.stroke.clone()
                }
            }
        };
    }
    effect.arpeggio = stroke_direction(form.arpeggio);
    effect.pick_stroke = stroke_direction(form.pick);
    effect.has_rasgueado = form.rasgueado;
    effect.fade_in = form.fade_in;
    effect.vibrato = form.vibrato;
    effect.slap_effect = match form.technique {
        None => SlapEffect::None,
        Some(Technique::Tapping) => SlapEffect::Tapping,
        Some(Technique::Slapping) => SlapEffect::Slapping,
        Some(Technique::Popping) => SlapEffect::Popping,
    };
    if form.tremolo_bar != before.tremolo_bar {
        effect.tremolo_bar = curve("tremolo_bar", &form.tremolo_bar)?;
    }
    if form.change != before.change {
        effect.mix_table_change = match &form.change {
            None => None,
            Some(form) => Some(change(form, effect.mix_table_change.as_ref())?),
        };
    }
    Ok(())
}

/// The chord with the diagram that the track has for this name, or only the name.
fn chord(name: &str, track: &Track) -> Chord {
    let voices = track.measures.iter().flat_map(|measure| &measure.voices);
    let mut chords = voices
        .flat_map(|voice| &voice.beats)
        .filter_map(|beat| beat.effect.chord.as_ref());
    if let Some(known) = chords.find(|chord| chord.name == name) {
        return known.clone();
    }
    let built = ChordSpec::parse(name).and_then(|spec| build_chord(&spec, track, None));
    let mut chord = built.unwrap_or_default();
    // The crate may spell the name in another way.
    name.clone_into(&mut chord.name);
    chord.length = u8::try_from(track.strings.len()).unwrap_or(u8::MAX);
    chord
}

fn change(form: &Change, old: Option<&MixTableChange>) -> Result<MixTableChange, String> {
    let item = |value: Option<u8>, all_tracks: bool| {
        value.map(|value| MixTableItem {
            value,
            duration: form.transition,
            all_tracks,
        })
    };
    let level = |name: &str, value: Option<u8>| {
        if let Some(value) = value {
            check_range(name, value, 0..=MAX_CHANGE_LEVEL)?;
        }
        Ok::<_, String>(item(value, form.all_tracks))
    };
    if form.tempo == Some(0) {
        return Err("tempo must be 1 to 255, not 0".to_owned());
    }
    if let Some(wah) = form.wah
        && wah != -2
        && !(0..=100).contains(&wah)
    {
        return Err(format!("wah must be 0 to 100, or -2 for off, not {wah}"));
    }
    let instrument = match form.instrument.as_deref().map(parse_instrument).transpose() {
        Ok(None) => None,
        Ok(Some(Instrument::Program(program))) => Some(program),
        Ok(Some(Instrument::Percussion)) => {
            return Err("the instrument of a change cannot be percussion".to_owned());
        }
        Err(error) => return Err(error.to_string()),
    };
    let old = old.cloned().unwrap_or_default();
    Ok(MixTableChange {
        instrument: item(instrument, form.all_tracks),
        volume: level("volume", form.volume)?,
        balance: level("pan", form.pan)?,
        chorus: level("chorus", form.chorus)?,
        reverb: level("reverb", form.reverb)?,
        phaser: level("phaser", form.phaser)?,
        tremolo: level("tremolo", form.tremolo)?,
        hide_tempo: old.hide_tempo && old.tempo.is_some(),
        tempo: item(form.tempo, true),
        tempo_name: form.tempo_name.clone().unwrap_or_default(),
        wah: form.wah.map(|value| WahEffect {
            value,
            display: true,
        }),
        ..old
    })
}

/// A curve through these points, or `None` without points.
fn curve(name: &str, points: &[CurvePoint]) -> Result<Option<BendEffect>, String> {
    if points.is_empty() {
        return Ok(None);
    }
    if points.len() < 2 {
        return Err(format!("{name} needs at least two points"));
    }
    if points
        .iter()
        .any(|point| point.at > BEND_EFFECT_MAX_POSITION)
        || points.windows(2).any(|pair| pair[1].at < pair[0].at)
    {
        return Err(format!(
            "the points of {name} must be in order, with `at` from 0 to {BEND_EFFECT_MAX_POSITION}"
        ));
    }
    for point in points {
        check_range(
            name,
            point.quarter_tones,
            -MAX_QUARTER_TONES..=MAX_QUARTER_TONES,
        )?;
    }
    let values = points.iter().map(|point| i16::from(point.quarter_tones));
    let furthest = values.max_by_key(|value| value.abs()).unwrap_or(0);
    Ok(Some(BendEffect {
        kind: curve_kind(name == "bend", points),
        value: furthest * CENTS_PER_QUARTER_TONE,
        points: points
            .iter()
            .map(|point| BendPoint {
                position: point.at,
                value: point.quarter_tones,
                vibrato: point.vibrato,
            })
            .collect(),
        ..BendEffect::default()
    }))
}

/// The preset of Guitar Pro that a curve looks like.
fn curve_kind(is_bend: bool, points: &[CurvePoint]) -> BendType {
    let mut values: Vec<_> = points.iter().map(|point| point.quarter_tones).collect();
    values.dedup();
    let turns = values.windows(3);
    let turns = turns
        .filter(|three| (three[1] > three[0]) != (three[2] > three[1]))
        .count();
    let (first, last) = (values[0], values[values.len() - 1]);
    let lowest = values.iter().copied().min().unwrap_or(0);
    if is_bend {
        return match (first, turns) {
            (0, 0) => BendType::Bend,
            (0, 1) => BendType::BendRelease,
            (0, _) => BendType::BendReleaseBend,
            _ if values.len() == 1 => BendType::Prebend,
            _ => BendType::PrebendRelease,
        };
    }
    match (first, last) {
        (0, 0) if lowest < 0 => BendType::Dip,
        (0, 0) => BendType::InvertedDip,
        (0, ..=0) => BendType::Dive,
        (0, _) => BendType::Return,
        (..=0, _) => BendType::ReleaseUp,
        _ => BendType::ReleaseDown,
    }
}

fn harmonic(form: Harmonic, old: Option<&HarmonicEffect>) -> HarmonicEffect {
    let kind = match form.kind {
        HarmonicKind::Natural => HarmonicType::Natural,
        HarmonicKind::Artificial => HarmonicType::Artificial,
        HarmonicKind::Tapped => HarmonicType::Tapped,
        HarmonicKind::Pinch => HarmonicType::Pinch,
        HarmonicKind::Semi => HarmonicType::Semi,
    };
    let old = old.filter(|old| old.kind == kind).cloned();
    HarmonicEffect {
        kind,
        fret: form.fret,
        ..old.unwrap_or_default()
    }
}

fn grace_effect(form: &GraceNote) -> Result<GraceEffect, String> {
    let duration = form.duration.unwrap_or(DEFAULT_GRACE_DURATION);
    check_one_of("the duration of the grace note", duration, &[16, 32, 64])?;
    Ok(GraceEffect {
        duration,
        fret: form.fret,
        is_dead: form.dead,
        is_on_beat: form.on_beat,
        transition: match form.transition {
            None => GraceEffectTransition::None,
            Some(Transition::Slide) => GraceEffectTransition::Slide,
            Some(Transition::Bend) => GraceEffectTransition::Bend,
            Some(Transition::Hammer) => GraceEffectTransition::Hammer,
        },
        velocity: velocity(form.dynamic),
    })
}

fn velocity(dynamic: Option<Dynamic>) -> i16 {
    let step = match dynamic.unwrap_or(Dynamic::F) {
        Dynamic::Ppp => 0,
        Dynamic::Pp => 1,
        Dynamic::P => 2,
        Dynamic::Mp => 3,
        Dynamic::Mf => 4,
        Dynamic::F => 5,
        Dynamic::Ff => 6,
        Dynamic::Fff => 7,
    };
    MIN_VELOCITY + step * VELOCITY_INCREMENT
}

fn slide(slide: &Slide) -> SlideType {
    match slide {
        Slide::IntoFromBelow => SlideType::IntoFromBelow,
        Slide::IntoFromAbove => SlideType::IntoFromAbove,
        Slide::Shift => SlideType::ShiftSlideTo,
        Slide::Legato => SlideType::LegatoSlideTo,
        Slide::OutDownwards => SlideType::OutDownwards,
        Slide::OutUpwards => SlideType::OutUpWards,
    }
}

fn fingering(finger: Option<Finger>) -> Fingering {
    match finger {
        None => Fingering::Open,
        Some(Finger::Thumb) => Fingering::Thumb,
        Some(Finger::Index) => Fingering::Index,
        Some(Finger::Middle) => Fingering::Middle,
        Some(Finger::Ring) => Fingering::Annular,
        Some(Finger::Little) => Fingering::Little,
    }
}

fn stroke_direction(direction: Option<Direction>) -> BeatStrokeDirection {
    match direction {
        None => BeatStrokeDirection::None,
        Some(Direction::Up) => BeatStrokeDirection::Up,
        Some(Direction::Down) => BeatStrokeDirection::Down,
    }
}

fn plain_duration(value: u16) -> Duration {
    Duration {
        value,
        ..Duration::default()
    }
}

fn check_one_of<T: PartialEq + std::fmt::Display>(
    name: &str,
    value: T,
    valid: &[T],
) -> Result<(), String> {
    if valid.contains(&value) {
        return Ok(());
    }
    let valid: Vec<_> = valid.iter().map(ToString::to_string).collect();
    Err(format!(
        "{name} must be one of {}, not {value}",
        valid.join(", ")
    ))
}

fn check_range<T: PartialOrd + std::fmt::Display>(
    name: &str,
    value: T,
    valid: RangeInclusive<T>,
) -> Result<(), String> {
    if valid.contains(&value) {
        return Ok(());
    }
    Err(format!(
        "{name} must be {} to {}, not {value}",
        valid.start(),
        valid.end()
    ))
}

#[cfg(test)]
mod tests {
    use guitarpro::BeatStatus;
    use serde_json::{Value, json};

    use super::super::{read_beat, read_voice};
    use super::*;
    use crate::storage::{FileKind, encode};
    use crate::test_songs::{self, frets, rest};

    fn form(json: Value) -> BeatForm {
        serde_json::from_value(json).unwrap()
    }

    fn guitar() -> Track {
        test_songs::band().tracks[0].clone()
    }

    fn drums() -> Track {
        test_songs::band().tracks[2].clone()
    }

    /// Writes a beat with this note and returns the reason of the refusal.
    fn refused_note(note: Value) -> String {
        let beat = form(json!({"duration": 4, "notes": [note]}));
        write_beat(&beat, None, &guitar()).unwrap_err()
    }

    #[test]
    fn writes_every_attribute_that_can_be_read() {
        for (mut song, names) in [test_songs::beat_attributes(), test_songs::note_attributes()] {
            let track = song.tracks[0].clone();
            let mut names = names.iter();
            for measure in &mut song.tracks[0].measures {
                for beat in &mut measure.voices[0].beats {
                    let read = read_beat(beat, false);
                    let written = write_beat(&read, None, &track).unwrap();
                    let name = names.next().unwrap_or(&"fill");
                    assert_eq!(read_beat(&written, false), read, "{name}");
                    *beat = written;
                }
            }
            for format in FileKind::ALL {
                encode(&song, format.newest(), &[]).unwrap();
            }
        }
    }

    #[test]
    fn writing_back_changes_nothing() {
        for song in test_songs::all() {
            for track in &song.tracks {
                let voices = track.measures.iter().flat_map(|measure| &measure.voices);
                for beat in voices.flat_map(|voice| &voice.beats) {
                    let read = read_beat(beat, track.percussion_track);
                    assert_eq!(&write_beat(&read, Some(beat), track).unwrap(), beat);
                }
            }
        }
    }

    #[test]
    fn a_changed_beat_keeps_what_the_form_does_not_show() {
        let song = test_songs::chords();
        let mut old = song.tracks[0].measures[0].voices[0].beats[0].clone();
        old.notes[0].swap_accidentals = true;
        let mut read = read_beat(&old, false);
        read.notes[0].fret = Some(5);
        read.text = Some("new".to_owned());
        let written = write_beat(&read, Some(&old), &song.tracks[0]).unwrap();
        assert_eq!(written.effect.chord, old.effect.chord);
        assert!(written.notes[0].swap_accidentals);
        assert_eq!((written.notes[0].value, written.text.as_str()), (5, "new"));
    }

    #[test]
    fn a_chord_name_gets_the_diagram_of_the_track() {
        let track = &test_songs::chords().tracks[0];
        let chord = |name: &str| {
            let beat = form(json!({"duration": 4, "chord": name}));
            write_beat(&beat, None, track)
                .unwrap()
                .effect
                .chord
                .unwrap()
        };
        assert_eq!(chord("F").strings.len(), 6, "the track has this diagram");
        assert_eq!(chord("Dm7").name, "Dm7");
        assert_eq!(chord("Riff A").name, "Riff A", "any text is possible");
    }

    #[test]
    fn keeps_a_chord_without_a_name() {
        let track = guitar();
        let nameless = Chord {
            strings: vec![0, 1, 0, 2, 3, -1],
            length: 6,
            ..Chord::default()
        };
        let mut old = frets(4, &[(1, 5)]);
        old.effect.chord = Some(nameless.clone());
        let shown = read_beat(&old, false);
        assert_eq!(shown.chord.as_deref(), Some(""));
        let written = write_beat(&shown, Some(&old), &track).unwrap();
        assert_eq!(written.effect.chord, Some(nameless));
        let written = write_beat(&shown, None, &track).unwrap();
        assert_eq!(written.effect.chord, None, "there is nothing to keep");
        let without = BeatForm {
            chord: None,
            ..shown
        };
        let written = write_beat(&without, Some(&old), &track).unwrap();
        assert_eq!(written.effect.chord, None);
    }

    #[test]
    fn a_rest_and_an_empty_place_have_no_notes() {
        let status = |json| write_beat(&form(json), None, &guitar()).map(|beat| beat.status);
        assert_eq!(status(json!({"duration": 4})), Ok(BeatStatus::Rest));
        assert_eq!(
            status(json!({"duration": 4, "empty": true})),
            Ok(BeatStatus::Empty)
        );
        let note = json!([{"string": 1, "fret": 0}]);
        assert_eq!(
            status(json!({"duration": 4, "notes": note})),
            Ok(BeatStatus::Normal)
        );
        assert!(status(json!({"duration": 4, "empty": true, "notes": note})).is_err());
        let old = frets(4, &[(1, 5)]);
        let silent = write_beat(&form(json!({"duration": 4})), Some(&old), &guitar()).unwrap();
        assert_eq!(silent, rest(4));
    }

    #[test]
    fn usual_values_can_be_given() {
        let explicit = form(
            json!({"duration": 4, "dots": 0, "text": "", "syllables": ["", ""],
            "tuplet": {"notes": 1, "in_time_of": 1}, "change": {}, "notes": [
            {"string": 1, "fret": 5, "pitch": "A4", "dynamic": "f", "trill": {"fret": 7, "speed": 16},
             "grace": {"fret": 3, "duration": 32, "dynamic": "f"}}]}),
        );
        let short = form(json!({"duration": 4, "notes": [
            {"string": 1, "fret": 5, "trill": {"fret": 7}, "grace": {"fret": 3}}]}));
        assert_eq!(normalize(&explicit, false), short);
        assert_eq!(normalize(&short, false), short);
    }

    #[test]
    fn writes_grace_beats() {
        let grace =
            form(json!({"duration": 16, "grace": "on_beat", "notes": [{"string": 2, "fret": 3}]}));
        let written = write_beat(&grace, None, &guitar()).unwrap();
        assert_eq!(read_beat(&written, false), grace);
        let effect = written.notes[0].effect.grace.clone().unwrap();
        assert_eq!(
            (effect.duration, effect.fret, effect.is_on_beat),
            (0, 3, true)
        );
        let mut plain = grace.clone();
        plain.grace = None;
        let written = write_beat(&plain, Some(&written), &guitar()).unwrap();
        assert_eq!(written.notes[0].effect.grace, None);
    }

    #[test]
    fn writes_percussion_on_different_lines() {
        let read = json!({"duration": 8, "notes": [{"percussion": 36}, {"percussion": 42}, {"percussion": 49}]});
        let written = write_beat(&form(read), None, &drums()).unwrap();
        let mut lines: Vec<_> = written.notes.iter().map(|note| note.string).collect();
        lines.dedup();
        assert_eq!(lines.len(), 3);
        assert_eq!(written.notes[1].value, 42);
        let keys: Vec<_> = (35..42).map(|key| json!({"percussion": key})).collect();
        let reason = write_beat(&form(json!({"duration": 8, "notes": keys})), None, &drums());
        assert!(reason.unwrap_err().contains("at most 6"));
    }

    #[test]
    fn refuses_notes_that_do_not_suit_the_track() {
        let reason = refused_note(json!({"string": 7, "fret": 0}));
        assert!(
            reason.contains("string 7") && reason.contains("strings 1 to 6"),
            "{reason}"
        );
        let reason = refused_note(json!({"string": 1, "fret": 25}));
        assert!(
            reason.contains("fret 25") && reason.contains("0 to 24"),
            "{reason}"
        );
        assert!(refused_note(json!({"string": 1})).contains("fret"));
        assert!(refused_note(json!({"fret": 1})).contains("string"));
        assert!(refused_note(json!({"percussion": 36})).contains("percussion track"));
        let drum = |note: Value| {
            write_beat(
                &form(json!({"duration": 4, "notes": [note]})),
                None,
                &drums(),
            )
            .unwrap_err()
        };
        assert!(drum(json!({"string": 1, "fret": 3})).contains("percussion"));
        assert!(drum(json!({"percussion": 128})).contains("0 to 127"));
        let twice =
            json!({"duration": 4, "notes": [{"string": 2, "fret": 1}, {"string": 2, "fret": 3}]});
        assert!(
            write_beat(&form(twice), None, &guitar())
                .unwrap_err()
                .contains("string 2")
        );
    }

    #[test]
    fn refuses_values_that_do_not_exist() {
        let point = |at: u8, value: i8| json!({"at": at, "quarter_tones": value});
        for (name, extra) in [
            ("duration", json!({"duration": 5})),
            ("dots", json!({"dots": 3})),
            ("tuplet", json!({"tuplet": {"notes": 4, "in_time_of": 0}})),
            ("speed", json!({"stroke": {"direction": "up", "speed": 5}})),
            (
                "tremolo_bar",
                json!({"tremolo_bar": [point(0, 0), point(13, 1)]}),
            ),
            (
                "tremolo_bar",
                json!({"tremolo_bar": [point(6, 0), point(2, 1)]}),
            ),
            ("tremolo_bar", json!({"tremolo_bar": [point(6, 0)]})),
            (
                "lyrics",
                json!({"syllables": ["a", "b", "c", "d", "e", "f"]}),
            ),
            ("tempo", json!({"change": {"tempo": 0}})),
            (
                "instrument",
                json!({"change": {"instrument": "percussion"}}),
            ),
            ("volume", json!({"change": {"volume": 17}})),
            ("wah", json!({"change": {"wah": 101}})),
            ("grace", json!({"grace": "on_beat"})),
        ] {
            let mut beat = json!({"duration": 4});
            for (key, value) in extra.as_object().unwrap() {
                beat[key] = value.clone();
            }
            let reason = write_beat(&form(beat), None, &guitar()).unwrap_err();
            assert!(reason.contains(name), "{name}: {reason}");
        }
        for (name, extra) in [
            ("tie", json!({"tie": true, "dead": true})),
            ("bend", json!({"bend": [point(0, 0), point(12, -1)]})),
            ("grace", json!({"grace": {"fret": 3, "duration": 8}})),
            ("grace", json!({"grace": {"fret": 40}})),
            ("trill", json!({"trill": {"fret": 3, "speed": 8}})),
            ("tremolo_picking", json!({"tremolo_picking": 4})),
            ("ornament", json!({"ornament": "Shake"})),
        ] {
            let mut note = json!({"string": 1, "fret": 5});
            for (key, value) in extra.as_object().unwrap() {
                note[key] = value.clone();
            }
            let reason = refused_note(note);
            assert!(reason.contains(name), "{name}: {reason}");
        }
    }

    #[test]
    fn chooses_the_kind_of_a_curve() {
        use guitarpro::model::legacy::enums::BendType;
        let kind = |values: &[i8], key: &str| {
            let points = (0..)
                .zip(values)
                .map(|(at, value)| json!({"at": 4 * at, "quarter_tones": value}));
            let points = Value::from_iter(points);
            let beat = if key == "bend" {
                json!({"duration": 4, "notes": [{"string": 1, "fret": 5, "bend": points}]})
            } else {
                json!({"duration": 4, "tremolo_bar": points})
            };
            let beat = write_beat(&form(beat), None, &guitar()).unwrap();
            let curve = beat
                .effect
                .tremolo_bar
                .or_else(|| beat.notes[0].effect.bend.clone());
            let curve = curve.unwrap();
            (curve.kind, curve.value)
        };
        assert_eq!(kind(&[0, 4], "bend"), (BendType::Bend, 100));
        assert_eq!(kind(&[0, 4, 0], "bend"), (BendType::BendRelease, 100));
        assert_eq!(
            kind(&[0, 4, 0, 4], "bend"),
            (BendType::BendReleaseBend, 100)
        );
        assert_eq!(kind(&[4, 4], "bend"), (BendType::Prebend, 100));
        assert_eq!(kind(&[4, 0], "bend"), (BendType::PrebendRelease, 100));
        assert_eq!(kind(&[0, -4, 0], "bar"), (BendType::Dip, -100));
        assert_eq!(kind(&[0, -4], "bar"), (BendType::Dive, -100));
        assert_eq!(kind(&[0, 4, 0], "bar"), (BendType::InvertedDip, 100));
    }

    #[test]
    fn reads_what_it_wrote_in_a_whole_song() {
        for song in test_songs::all() {
            let track = &song.tracks[0];
            for voice in track.measures.iter().flat_map(|measure| &measure.voices) {
                let forms = read_voice(voice, track.percussion_track);
                for form in forms {
                    let written = write_beat(&form, None, track).unwrap();
                    assert_eq!(read_beat(&written, track.percussion_track), form);
                }
            }
        }
    }
}
