//
//   compare.rs
//   guitar_pro_mcp::domain::compare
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

//! Finds what a written file does not contain.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use guitarpro::{Beat, GraceEffectTransition, Measure, PageSetup, SlideType, Song, Track};
use serde::Serialize;
use serde_json::{Map, Value};

use super::music::{BeatForm, NoteForm, is_silent, read_headers, read_voice};
use super::names::program_name;
use super::names::{color_name, pitch_name};
use super::normal::voices_mut;
use super::numbers::{MeasureIndex, TrackIndex};
use super::time::is_grace_beat;
use super::{graces, similes};

const USUAL_VOLUME: i8 = 104;
const USUAL_PAN: i8 = 64;

/// The most places that a loss names.
const MAX_PLACES: usize = 5;

/// Something that a written file does not contain, or not in the same way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Loss {
    /// The attribute, named as in the results of the reading tools.
    pub(crate) what: String,
    pub(crate) count: u32,
    /// The first places, such as `track 1, measure 4`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) places: Vec<String>,
}

impl fmt::Display for Loss {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} ({}", self.what, self.count)?;
        if let Some(place) = self.places.first() {
            write!(formatter, ", first at {place}")?;
        }
        write!(formatter, ")")
    }
}

/// Collects losses by name.
#[derive(Debug, Default)]
struct Losses(BTreeMap<String, Loss>);

impl Losses {
    fn add(&mut self, what: &str, place: Option<String>) {
        let loss = self.0.entry(what.to_owned()).or_insert_with(|| Loss {
            what: what.to_owned(),
            count: 0,
            places: Vec::new(),
        });
        loss.count += 1;
        if let Some(place) = place
            && loss.places.len() < MAX_PLACES
            && !loss.places.contains(&place)
        {
            loss.places.push(place);
        }
    }
}

/// What `after`, a song read from a written file, lacks or has changed compared with `before`.
/// Both are in normal form. Usual values that are missing are no loss.
pub(super) fn compare(before: &Song, after: &Song) -> Vec<Loss> {
    let mut losses = Losses::default();
    let (mut before, mut after) = (before.clone(), after.clone());
    for (track, written) in before.tracks.iter_mut().zip(&after.tracks) {
        let marked = |measure: &Measure| measure.simile_mark.is_some();
        if !written.measures.iter().any(marked) {
            similes::expand(track);
        }
    }
    for song in [&mut before, &mut after] {
        graces::to_beats(song);
        song.tracks.iter_mut().for_each(unify_grace_beats);
    }
    for what in changed(&song_facts(&before), &song_facts(&after)) {
        losses.add(what, None);
    }
    for _ in after.sync_points.len()..before.sync_points.len() {
        losses.add("sync_points", None);
    }
    compare_headers(&before, &after, &mut losses);
    if before.measure_headers.len() != after.measure_headers.len() {
        losses.add("measures", None);
    }
    for (index, track) in before.tracks.iter().enumerate() {
        let place = format!("track {}", TrackIndex(index));
        let Some(written) = after.tracks.get(index) else {
            losses.add("tracks", Some(place));
            continue;
        };
        let facts = (track_facts(&before, track), track_facts(&after, written));
        for what in changed(&facts.0, &facts.1) {
            losses.add(what, Some(place.clone()));
        }
        for _ in 0..lost_lyrics(track, written) {
            losses.add("lyrics", Some(place.clone()));
        }
        for (bar, (measure, other)) in track.measures.iter().zip(&written.measures).enumerate() {
            let place = format!("{place}, measure {}", MeasureIndex(bar));
            compare_measures((track, measure), (written, other), &mut |what| {
                losses.add(what, Some(place.clone()));
            });
        }
    }
    losses.0.into_values().collect()
}

/// The number of lyric lines that lost words without notes. Words with notes are compared as
/// syllables of the beats.
fn lost_lyrics(before: &Track, after: &Track) -> usize {
    let letters = |text: &str| text.chars().filter(|sign| sign.is_alphanumeric()).count();
    let line_letters = |track: &Track, line: u8| -> usize {
        let lines = track.lyrics.iter().filter(|(number, ..)| *number == line);
        lines.map(|(_, _, text)| letters(text)).sum()
    };
    let sung_letters = |line: u8| -> usize {
        let voices = before.measures.iter().flat_map(|measure| &measure.voices);
        let beats = voices.flat_map(|voice| &voice.beats);
        let syllables = beats.filter_map(|beat| beat.lyrics.get(usize::from(line)));
        syllables.map(|syllable| letters(syllable)).sum()
    };
    let lines: BTreeSet<_> = before.lyrics.iter().map(|(line, ..)| *line).collect();
    let is_shorter = |line: &u8| {
        let all = line_letters(before, *line);
        line_letters(after, *line) < all && sung_letters(*line) < all
    };
    lines.into_iter().filter(is_shorter).count()
}

/// Removes differences between grace beats that only come from their form.
fn unify_grace_beats(track: &mut Track) {
    let beats = voices_mut(track).flat_map(|voice| &mut voice.beats);
    for beat in beats.filter(|beat| is_grace_beat(beat)) {
        beat.duration.value = graces::note_value(beat.duration.value);
        for slide in beat
            .notes
            .iter_mut()
            .flat_map(|note| &mut note.effect.slides)
        {
            if *slide == SlideType::ShiftSlideTo {
                *slide = SlideType::LegatoSlideTo;
            }
        }
    }
}

type Facts = BTreeMap<&'static str, String>;

/// The names of facts that are missing or different in `after`.
fn changed<'a>(before: &'a Facts, after: &'a Facts) -> impl Iterator<Item = &'static str> {
    before
        .iter()
        .filter(|(name, value)| after.get(*name) != Some(value))
        .map(|(name, _)| *name)
}

/// Properties of the whole song that differ from the usual value.
fn song_facts(song: &Song) -> Facts {
    let page = |setup: &PageSetup| format!("{setup:?}");
    let texts = [
        ("title", &song.name),
        ("subtitle", &song.subtitle),
        ("artist", &song.artist),
        ("album", &song.album),
        ("words", &song.words),
        ("music", &song.author),
        ("copyright", &song.copyright),
        ("transcriber", &song.transcriber),
        ("instructions", &song.instructions),
        ("tempo_name", &song.tempo_name),
    ];
    let mut facts: Facts = texts
        .into_iter()
        .map(|(name, text)| (name, text.trim_end().to_owned()))
        .collect();
    facts.insert("notices", song.notice.join("\n").trim_end().to_owned());
    if song.hide_tempo {
        facts.insert("tempo_hidden", "true".to_owned());
    }
    if page(&song.page_setup) != page(&PageSetup::default()) {
        facts.insert("page_setup", page(&song.page_setup));
    }
    facts.retain(|_, value| !value.is_empty());
    facts
}

/// Properties of a track that differ from the usual value.
fn track_facts(song: &Song, track: &Track) -> Facts {
    let channel = song
        .channels
        .get(track.channel_index)
        .cloned()
        .unwrap_or_default();
    let usual = Track::default();
    let mut facts = Facts::new();
    facts.insert("name", track.name.clone());
    facts.insert("capo", track.offset.to_string());
    facts.insert("color", color_name(track.color));
    facts.insert("percussion", track.percussion_track.to_string());
    if !track.percussion_track {
        let program = track.midi_program_gpif.unwrap_or(channel.instrument);
        facts.insert("instrument", program_name(program));
        facts.insert("frets", track.fret_count.to_string());
        let strings = track.strings.iter();
        let pitches: Vec<_> = strings.map(|string| pitch_name(string.1.into())).collect();
        facts.insert("tuning", pitches.join(" "));
    }
    if !track.short_name.is_empty() {
        facts.insert("short_name", track.short_name.clone());
    }
    let levels = [
        ("volume", channel.volume, USUAL_VOLUME),
        ("pan", channel.balance, USUAL_PAN),
        ("chorus", channel.chorus, 0),
        ("reverb", channel.reverb, 0),
        ("phaser", channel.phaser, 0),
        ("tremolo", channel.tremolo, 0),
    ];
    let levels = levels
        .into_iter()
        .filter(|(_, level, usual)| level != usual);
    facts.extend(levels.map(|(name, level, _)| (name, level.to_string())));
    let (settings, normal) = (&track.settings, &usual.settings);
    let switches = [
        ("mute", track.mute, usual.mute),
        ("solo", track.solo, usual.solo),
        ("visible", track.visible, usual.visible),
        (
            "twelve_string",
            track.twelve_stringed_guitar_track,
            usual.twelve_stringed_guitar_track,
        ),
        ("banjo", track.banjo_track, usual.banjo_track),
        ("show_tuning", track.indicate_tuning, usual.indicate_tuning),
        ("tablature", settings.tablature, normal.tablature),
        ("standard_notation", settings.notation, normal.notation),
        ("show_rhythm", settings.show_rhythm, normal.show_rhythm),
        (
            "diagrams_below",
            settings.diagram_are_below,
            normal.diagram_are_below,
        ),
        ("diagram_list", settings.diagram_list, normal.diagram_list),
        (
            "diagrams_in_score",
            settings.diagram_in_score,
            normal.diagram_in_score,
        ),
        (
            "auto_let_ring",
            settings.auto_let_ring,
            normal.auto_let_ring,
        ),
        ("auto_brush", settings.auto_brush, normal.auto_brush),
        (
            "extend_rhythm",
            settings.extend_rhythmic,
            normal.extend_rhythmic,
        ),
    ];
    let switches = switches
        .into_iter()
        .filter(|(_, value, usual)| value != usual);
    facts.extend(switches.map(|(name, value, _)| (name, value.to_string())));
    facts
}

fn compare_headers(before: &Song, after: &Song, losses: &mut Losses) {
    let forms = |song: &Song| -> BTreeMap<usize, Map<String, Value>> {
        let headers = read_headers(song).into_iter();
        headers
            .map(|header| (header.measure, attributes(&header)))
            .collect()
    };
    let (before, after) = (forms(before), forms(after));
    let measures: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let none = Map::new();
    for measure in measures {
        let forms = [&before, &after].map(|forms| forms.get(measure).unwrap_or(&none));
        for what in differences(forms[0], forms[1]) {
            if what != "measure" {
                losses.add(what, Some(format!("measure {measure}")));
            }
        }
    }
}

/// The attributes of a form that do not have their usual value.
fn attributes<T: Serialize>(form: &T) -> Map<String, Value> {
    match serde_json::to_value(form) {
        Ok(Value::Object(attributes)) => attributes,
        _ => Map::new(),
    }
}

/// The names of attributes that are not the same in both forms.
fn differences<'a>(
    before: &'a Map<String, Value>,
    after: &'a Map<String, Value>,
) -> impl Iterator<Item = &'a str> {
    let lost = before
        .iter()
        .filter(|(name, value)| after.get(*name) != Some(value));
    let new = after.iter().filter(|(name, _)| !before.contains_key(*name));
    lost.chain(new).map(|(name, _)| name.as_str())
}

/// Compares a measure of a track in both songs and calls `lost` with the name of each difference.
fn compare_measures(
    (track, measure): (&Track, &Measure),
    (written_track, written): (&Track, &Measure),
    lost: &mut dyn FnMut(&str),
) {
    if measure.simile_mark != written.simile_mark {
        lost("simile_mark");
    }
    for index in 0..measure.voices.len().max(written.voices.len()) {
        let voices = (measure.voices.get(index), written.voices.get(index));
        let read = |voice: Option<&guitarpro::Voice>, track: &Track| {
            voice
                .map(|voice| read_voice(voice, track.percussion_track))
                .unwrap_or_default()
        };
        let forms = (read(voices.0, track), read(voices.1, written_track));
        if is_silent(&forms.0) && is_silent(&forms.1) {
            continue;
        }
        if forms.0.is_empty() || forms.1.is_empty() {
            lost("voices");
            continue;
        }
        if forms.0.len() != forms.1.len() {
            lost("beats");
            continue;
        }
        for (before, after) in forms.0.into_iter().zip(forms.1) {
            compare_beats(before, after, lost);
        }
        let beats = |voice: Option<&guitarpro::Voice>| {
            voice.map(|voice| voice.beats.clone()).unwrap_or_default()
        };
        for (before, after) in beats(voices.0).iter().zip(&beats(voices.1)) {
            if diagram(before, track) != diagram(after, written_track) {
                lost("beats.chord.diagram");
            }
            if has_bent_grace(before) && !has_bent_grace(after) {
                lost("beats.notes.grace.transition");
            }
        }
    }
}

/// The frets of the chord diagram above a beat.
fn diagram(beat: &Beat, track: &Track) -> Option<Vec<i8>> {
    let chord = beat.effect.chord.as_ref()?;
    let frets = chord.strings.iter().take(track.strings.len()).copied();
    let frets: Vec<_> = frets.collect();
    frets.iter().any(|&fret| fret >= 0).then_some(frets)
}

/// The form of a grace beat does not show this transition.
fn has_bent_grace(beat: &Beat) -> bool {
    let mut graces = beat
        .notes
        .iter()
        .filter_map(|note| note.effect.grace.as_ref());
    graces.any(|grace| grace.transition == GraceEffectTransition::Bend)
}

fn compare_beats(mut before: BeatForm, mut after: BeatForm, lost: &mut dyn FnMut(&str)) {
    if before == after {
        return;
    }
    let place = |note: &NoteForm| (note.string, note.percussion);
    let mut notes = (
        std::mem::take(&mut before.notes),
        std::mem::take(&mut after.notes),
    );
    notes.0.sort_by_key(place);
    notes.1.sort_by_key(place);
    if notes.0.iter().map(place).eq(notes.1.iter().map(place)) {
        for (before, after) in notes.0.iter().zip(&notes.1) {
            for what in differences(&attributes(before), &attributes(after)) {
                lost(&format!("beats.notes.{what}"));
            }
        }
    } else {
        lost("beats.notes");
    }
    let changes = (
        attributes(&before.change.take().unwrap_or_default()),
        attributes(&after.change.take().unwrap_or_default()),
    );
    for what in differences(&changes.0, &changes.1) {
        lost(&format!("beats.change.{what}"));
    }
    for what in differences(&attributes(&before), &attributes(&after)) {
        lost(&format!("beats.{what}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_songs;

    fn names(before: &Song, after: &Song) -> Vec<String> {
        compare(before, after)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn equal_songs_have_no_losses() {
        for song in [
            test_songs::band(),
            test_songs::beat_attributes().0,
            test_songs::note_attributes().0,
            test_songs::lyrics(),
            test_songs::chords(),
            test_songs::repeats(),
            test_songs::simile_marks(),
        ] {
            assert_eq!(names(&song, &song), Vec::<String>::new());
        }
    }

    #[test]
    fn finds_metadata_and_settings() {
        let mut before = test_songs::band();
        before.album = "Live".to_owned();
        before.page_setup.page_size.x = 100;
        before.tracks[1].mute = true;
        before.tracks[2].color = 0x0000ff;
        before.channels[2].chorus = 50;
        before.tracks[0].strings[5].1 = 38;
        assert_eq!(
            names(&before, &test_songs::band()),
            [
                "album (1)",
                "chorus (1, first at track 2)",
                "color (1, first at track 3)",
                "mute (1, first at track 2)",
                "page_setup (1)",
                "tuning (1, first at track 1)",
            ]
        );
        assert!(
            names(&test_songs::band(), &before)
                .contains(&"tuning (1, first at track 1)".to_owned())
        );
    }

    #[test]
    fn finds_measure_attributes() {
        let song = test_songs::repeats();
        let mut after = song.clone();
        after.measure_headers[7].directions.clear();
        after.measure_headers[0].triplet_feel = guitarpro::TripletFeel::None;
        assert_eq!(
            names(&song, &after),
            [
                "directions (1, first at measure 8)",
                "triplet_feel (2, first at measure 1)"
            ]
        );
        let mut after = test_songs::tempo_changes();
        after.measure_headers[4].tempo = 0;
        assert_eq!(
            names(&test_songs::tempo_changes(), &after),
            ["tempo (1, first at measure 5)"]
        );
    }

    #[test]
    fn finds_every_attribute_of_beats_and_notes() {
        for (song, names_of_beats) in [test_songs::beat_attributes(), test_songs::note_attributes()]
        {
            let mut place = 0;
            for bar in 0..song.measure_headers.len() {
                for beat in 0..song.tracks[0].measures[bar].voices[0].beats.len() {
                    let Some(name) = names_of_beats.get(place) else {
                        break;
                    };
                    place += 1;
                    if ["plain", "rest", "eighth", "sixteenth", "half"].contains(name) {
                        continue;
                    }
                    let mut after = song.clone();
                    let changed = &mut after.tracks[0].measures[bar].voices[0].beats[beat];
                    let string = changed.notes[0].string;
                    let fret = changed.notes[0].value;
                    *changed = test_songs::frets(4, &[(string, fret)]);
                    let losses = compare(&song, &after);
                    assert!(!losses.is_empty(), "{name}");
                    let expected = format!("track 1, measure {}", bar + 1);
                    assert!(
                        losses.iter().all(|loss| loss.places == [expected.as_str()]),
                        "{name}: {losses:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn finds_missing_notes_beats_and_voices() {
        let before = test_songs::band();
        let mut after = before.clone();
        let measures = &mut after.tracks[0].measures;
        measures[1].voices[0].beats[0].notes.pop();
        measures[2].voices[0].beats.pop();
        measures[3].voices[0].beats[0].notes[0].value = 20;
        assert_eq!(
            names(&before, &after),
            [
                "beats (1, first at track 1, measure 3)",
                "beats.notes (1, first at track 1, measure 2)",
                "beats.notes.fret (1, first at track 1, measure 4)"
            ]
        );
        let mut two_voices = before.clone();
        let voice = two_voices.tracks[0].measures[0].voices[0].clone();
        two_voices.tracks[0].measures[0].voices.push(voice);
        assert_eq!(
            names(&two_voices, &before),
            ["voices (1, first at track 1, measure 1)"]
        );
    }

    #[test]
    fn finds_lost_words_without_notes() {
        let short = test_songs::lyrics();
        let mut long = short.clone();
        long.tracks[0].lyrics[0].2 += " and all the others";
        assert_eq!(names(&long, &short), ["lyrics (1, first at track 1)"]);
        assert_eq!(names(&long, &long), Vec::<String>::new());
        let mut spaced = short.clone();
        spaced.tracks[0].lyrics[0].2 = "Hel-lo\r\nworld ".to_owned();
        assert_eq!(names(&spaced, &short), Vec::<String>::new());
    }

    #[test]
    fn the_form_of_grace_notes_does_not_matter() {
        let mut before = test_songs::band();
        before.tracks[0].measures[0].voices[0].beats[1].notes[0]
            .effect
            .grace = Some(guitarpro::model::legacy::effects::GraceEffect {
            duration: 32,
            fret: 5,
            ..Default::default()
        });
        let mut after = before.clone();
        graces::to_beats(&mut after);
        assert_eq!(names(&before, &after), Vec::<String>::new());
        assert_eq!(names(&after, &before), Vec::<String>::new());
        assert_eq!(names(&before, &test_songs::band()).len(), 1);
    }
}
