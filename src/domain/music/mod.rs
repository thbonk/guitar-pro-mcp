//
//   mod.rs
//   guitar_pro_mcp::domain::music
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

//! The compact form of beats and notes that the tools read and write.
//!
//! Attributes with their usual value are left out. The descriptions end up in the parameter
//! schema, where a model reads them.

mod header;
mod read;
mod write;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(crate) use header::{
    DEFAULT_MARKER_COLOR, DirectionForm, HeaderForm, TripletFeelForm, read_headers,
    time_signature_name,
};
pub(super) use read::DEFAULT_TRILL_SPEED;
pub(crate) use read::{is_silent, read_beat, read_voice, show_pitches};
pub(crate) use write::{normalize, write_beat};

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Notes that are struck together, or a rest if there are no notes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct BeatForm {
    /// Note value: 1 (whole), 2, 4 (quarter), 8, 16, 32, 64 or 128.
    pub(crate) duration: u16,
    /// 1 for dotted, 2 for double dotted.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) dots: u8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) tuplet: Option<Tuplet>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) notes: Vec<NoteForm>,
    /// Marks grace notes that are a beat of their own. They take no time in the measure.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) grace: Option<GraceBeat>,
    /// Marks a place without music that takes no time.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) empty: bool,
    /// Text above the beat.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) text: Option<String>,
    /// Chord name above the beat, such as "Am7".
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) chord: Option<String>,
    /// Syllable of each line of lyrics.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) syllables: Vec<String>,
    /// Strum across the strings.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) stroke: Option<Stroke>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) arpeggio: Option<Direction>,
    /// Direction of the pick.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) pick: Option<Direction>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) rasgueado: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) fade_in: bool,
    /// Wide vibrato of the whole beat, made with the tremolo bar.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) vibrato: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) technique: Option<Technique>,
    /// Movement of the tremolo bar.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) tremolo_bar: Vec<CurvePoint>,
    /// The notes sound this much higher or lower than written.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) octave: Option<OctaveShift>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) hairpin: Option<HairpinForm>,
    /// A slur leads to the next beat.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) slur_start: bool,
    /// A slur comes from the previous beat.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) slur_end: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) change: Option<Change>,
}

/// A note, given by `string` and `fret`, or by `percussion` on a percussion track.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoteForm {
    /// 1 is the top line of the tablature, on a guitar the high E string.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) string: Option<i8>,
    /// Counted from the capo; 0 is the open string.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) fret: Option<i16>,
    /// General MIDI percussion key, such as 36 bass drum, 38 snare, 42 closed hi-hat.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) percussion: Option<i16>,
    /// Name of the percussion key. Only in results.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) name: Option<String>,
    /// Pitch such as "F#4". Only in results.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) pitch: Option<String>,
    /// Holds the previous note on this string.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) tie: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) dead: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) ghost: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) accent: Option<Accent>,
    /// Default "f".
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) dynamic: Option<Dynamic>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) let_ring: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) palm_mute: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) staccato: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) vibrato: bool,
    /// Hammer-on or pull-off to the next note on this string.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) hammer: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) slides: Vec<Slide>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) bend: Vec<CurvePoint>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) harmonic: Option<Harmonic>,
    /// Grace note before this note on the same string.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) grace: Option<GraceNote>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) trill: Option<Trill>,
    /// Note value of the tremolo picking: 8, 16 or 32.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) tremolo_picking: Option<u16>,
    /// Finger of the fretting hand.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) left_finger: Option<Finger>,
    /// Finger of the picking hand.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) right_finger: Option<Finger>,
    /// "Turn", "InvertedTurn", "UpperMordent" or "LowerMordent".
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) ornament: Option<String>,
}

/// `notes` notes in the time of `in_time_of`; a triplet is 3 in the time of 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tuplet {
    pub(crate) notes: u8,
    pub(crate) in_time_of: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GraceBeat {
    BeforeBeat,
    OnBeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stroke {
    pub(crate) direction: Direction,
    /// Speed as a note value, 4 (slow) to 128. Default 16.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) speed: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Technique {
    Tapping,
    Slapping,
    Popping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) enum OctaveShift {
    #[serde(rename = "8va")]
    Up,
    #[serde(rename = "15ma")]
    TwoUp,
    #[serde(rename = "8vb")]
    Down,
    #[serde(rename = "15mb")]
    TwoDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HairpinForm {
    Crescendo,
    Decrescendo,
}

/// A point of a pitch curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CurvePoint {
    /// Position in the note, 0 (start) to 12 (end).
    pub(crate) at: u8,
    /// Change of pitch; 4 is a whole tone.
    pub(crate) quarter_tones: i8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) vibrato: bool,
}

/// New settings that apply from this beat on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    /// Quarter notes per minute, 1 to 255. A change at the start of a measure belongs into
    /// update_measures.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) tempo: Option<u8>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) tempo_name: Option<String>,
    /// General MIDI name or number.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) instrument: Option<String>,
    /// 0 to 16, like the other effects.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) volume: Option<u8>,
    /// 0 (left) to 16 (right).
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) pan: Option<u8>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) chorus: Option<u8>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) reverb: Option<u8>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) phaser: Option<u8>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) tremolo: Option<u8>,
    /// Pedal position 0 to 100, or -2 for off.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) wah: Option<i8>,
    /// Number of beats until the new values are reached.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) transition: u8,
    /// Mixer settings apply to all tracks.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) all_tracks: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Accent {
    Normal,
    Heavy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Dynamic {
    Ppp,
    Pp,
    P,
    Mp,
    Mf,
    F,
    Ff,
    Fff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Slide {
    IntoFromBelow,
    IntoFromAbove,
    /// To the next note, which is picked.
    Shift,
    /// To the next note, which is not picked.
    Legato,
    OutDownwards,
    OutUpwards,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Harmonic {
    pub(crate) kind: HarmonicKind,
    /// Fret that is touched or tapped.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) fret: Option<i8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HarmonicKind {
    Natural,
    Artificial,
    Tapped,
    Pinch,
    Semi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GraceNote {
    pub(crate) fret: i8,
    /// Note value: 16, 32 or 64. Default 32.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) duration: Option<u8>,
    /// How it leads to the note.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) transition: Option<Transition>,
    /// Starts on the beat instead of before it.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) on_beat: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) dead: bool,
    /// Default "f".
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) dynamic: Option<Dynamic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Transition {
    Slide,
    Bend,
    Hammer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Trill {
    /// The fret that alternates with the note.
    pub(crate) fret: i8,
    /// Speed as a note value: 16, 32 or 64. Default 16.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) speed: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Finger {
    Thumb,
    Index,
    Middle,
    Ring,
    Little,
}
