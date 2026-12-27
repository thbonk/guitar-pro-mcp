//
//   analysis.rs
//   guitar_pro_mcp::mcp::analysis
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

//! Tools that analyse songs.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GuitarProServer;
use super::blocking::run_blocking;
use super::error::ToolError;
use super::output::{MAX_RESULT_BYTES, cut_to_fit, reply};
use super::strict::Strict;
use crate::domain::DomainError;
use crate::domain::analysis::comparison::{Comparison, compare_songs};
use crate::domain::analysis::harmony::{Harmony, analyze_harmony};
use crate::domain::analysis::playability::{
    FingeredBeat, Playability, analyze_playability, suggest_fingers,
};
use crate::domain::analysis::positions::{
    BeatPositions, PassagePaths, positions_of_beat, positions_of_passage,
};
use crate::domain::analysis::structure::{Structure, analyze_structure};
use crate::domain::numbers::{MeasureIndex, TrackIndex, measure_range};

/// Room for everything but the lists in a result.
const REST_BYTES: usize = 2_000;
/// Room for the changes of the key.
const KEY_BYTES: usize = 3_000;
/// Room for each of several lists in a result.
const LIST_BYTES: usize = 4_000;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnalyzeHarmony {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// First measure. Default 1.
    from: Option<usize>,
    /// Last measure. Default: the end of the song.
    to: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnalyzeStructure {
    /// Song id from open_song or create_song.
    song: String,
    /// Compare the sections of this track only. Default: all tracks.
    track: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnalyzePlayability {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// Also suggest a fingering, starting at this measure.
    fingering_from: Option<usize>,
    /// Last measure with a suggested fingering. Default: only one measure.
    fingering_to: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FindPositions {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// Measure, or first measure of the passage.
    measure: usize,
    /// Number of a single beat in the list of read_measures. Without it, whole measures are
    /// searched as one passage.
    beat: Option<usize>,
    /// Last measure of the passage. Default: only one measure.
    to_measure: Option<usize>,
    /// Default 1.
    voice: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompareSongs {
    /// Song id from open_song or create_song.
    song: String,
    /// Id of the song to compare with.
    other: String,
}

#[derive(Debug, Serialize)]
struct HarmonyResult {
    track: usize,
    #[serde(flatten)]
    harmony: Harmony,
    /// The list of chords was too long; the rest starts in this measure.
    #[serde(skip_serializing_if = "Option::is_none")]
    chords_continue_from: Option<usize>,
}

#[derive(Debug, Serialize)]
struct PlayabilityResult {
    track: usize,
    #[serde(flatten)]
    playability: Playability,
    #[serde(skip_serializing_if = "Option::is_none")]
    fingering: Option<Vec<FingeredBeat>>,
    /// The fingering was too long; the rest starts in this measure.
    #[serde(skip_serializing_if = "Option::is_none")]
    fingering_continues_from: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Positions {
    Beat(BeatPositions),
    Passage(PassagePaths),
}

#[tool_router(router = analysis_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// Name the chords that sound on the beats of a track, the most likely keys and scales, and
    /// where the key changes. Pitches count as they sound, with the capo.
    #[tool(annotations(title = "Analyze harmony", read_only_hint = true))]
    async fn analyze_harmony(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<AnalyzeHarmony>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.harmony(&parameters)).await)
    }

    /// Describe how a song is built: sections with letters for equal ones, repeats with endings,
    /// the order in which the measures play, and simile marks.
    #[tool(annotations(title = "Analyze structure", read_only_hint = true))]
    async fn analyze_structure(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<AnalyzeStructure>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.structure(&parameters)).await)
    }

    /// Rate how hard a track is for the fretting hand, with the hardest measures and the reasons.
    /// On request, suggest a fingering: each note is [string, fret, finger], with fingers from 1
    /// (index) to 4 (little) and 0 for none.
    #[tool(annotations(title = "Analyze playability", read_only_hint = true))]
    async fn analyze_playability(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<AnalyzePlayability>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.playability(&parameters)).await)
    }

    /// Find other places on the neck: for one beat the same notes on other strings and other
    /// voicings of the chord, for whole measures with up to 256 beats complete paths. Each note is
    /// [string, fret, finger], with fingers from 1 (index) to 4 (little) and 0 for none.
    #[tool(annotations(title = "Find positions", read_only_hint = true))]
    async fn find_positions(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<FindPositions>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.positions(&parameters)).await)
    }

    /// Compare the notation of two open songs, whatever their formats: which tracks belong
    /// together, which measures differ, and which only sound higher or lower.
    #[tool(annotations(title = "Compare songs", read_only_hint = true))]
    async fn compare_songs(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<CompareSongs>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.comparison(&parameters)).await)
    }
}

impl GuitarProServer {
    fn harmony(&self, parameters: &AnalyzeHarmony) -> Result<HarmonyResult, ToolError> {
        let (_, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let song = &document.song;
        let track = TrackIndex::from_number(song, parameters.track)?;
        let to = parameters.to.unwrap_or(song.measure_headers.len());
        let range = measure_range(song, parameters.from.unwrap_or(1), Some(to))?;
        let mut harmony = analyze_harmony(song, track, &range)?;
        let measures: Vec<_> = harmony.chords.iter().map(|chord| chord.measure).collect();
        cut_to_fit(&mut harmony.key_changes, KEY_BYTES);
        cut_to_fit(
            &mut harmony.chords,
            MAX_RESULT_BYTES - KEY_BYTES - REST_BYTES,
        );
        Ok(HarmonyResult {
            track: parameters.track,
            chords_continue_from: measures.get(harmony.chords.len()).copied(),
            harmony,
        })
    }

    fn structure(&self, parameters: &AnalyzeStructure) -> Result<Structure, ToolError> {
        let (_, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let song = &document.song;
        let track = match parameters.track {
            Some(track) => Some(TrackIndex::from_number(song, track)?),
            None => None,
        };
        let mut structure = analyze_structure(song, track);
        let cut = [
            ("sections", cut_to_fit(&mut structure.sections, LIST_BYTES)),
            ("tracks", cut_to_fit(&mut structure.tracks, LIST_BYTES)),
            ("repeats", cut_to_fit(&mut structure.repeats, LIST_BYTES)),
            (
                "play_order",
                cut_to_fit(&mut structure.play_order, LIST_BYTES),
            ),
            (
                "simile_marks",
                cut_to_fit(&mut structure.simile_marks, LIST_BYTES),
            ),
        ];
        let cut = cut.into_iter().filter(|(_, is_cut)| *is_cut);
        let cut: Vec<_> = cut.map(|(name, _)| name).collect();
        if !cut.is_empty() {
            structure
                .notes
                .push(format!("too long and cut: {}", cut.join(", ")));
        }
        Ok(structure)
    }

    fn playability(&self, parameters: &AnalyzePlayability) -> Result<PlayabilityResult, ToolError> {
        let (_, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let song = &document.song;
        let track = TrackIndex::from_number(song, parameters.track)?;
        let range = match (parameters.fingering_from, parameters.fingering_to) {
            (Some(from), to) => Some(measure_range(song, from, to)?),
            (None, Some(_)) => {
                return Err(
                    DomainError::Invalid("fingering_to needs fingering_from".to_owned()).into(),
                );
            }
            (None, None) => None,
        };
        let mut playability = analyze_playability(song, track)?;
        cut_to_fit(&mut playability.unplayable_measures, LIST_BYTES);
        let mut fingering = match range {
            Some(range) => Some(suggest_fingers(song, track, &range)?),
            None => None,
        };
        let mut continues_from = None;
        if let Some(beats) = &mut fingering {
            let measures: Vec<_> = beats.iter().map(|beat| beat.measure).collect();
            cut_to_fit(beats, MAX_RESULT_BYTES - LIST_BYTES - REST_BYTES);
            continues_from = measures.get(beats.len()).copied();
        }
        Ok(PlayabilityResult {
            track: parameters.track,
            playability,
            fingering,
            fingering_continues_from: continues_from,
        })
    }

    fn positions(&self, parameters: &FindPositions) -> Result<Positions, ToolError> {
        let (_, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let song = &document.song;
        let track = TrackIndex::from_number(song, parameters.track)?;
        let zero_based = |name: &str, number: usize| {
            number.checked_sub(1).ok_or_else(|| {
                DomainError::Invalid(format!("{name} 0 does not exist; the first one is 1"))
            })
        };
        let voice = zero_based("voice", parameters.voice.unwrap_or(1))?;
        let range = measure_range(song, parameters.measure, parameters.to_measure)?;
        let Some(beat) = parameters.beat else {
            let mut paths = positions_of_passage(song, track, voice, &range)?;
            paths.leave_out_long_notes(MAX_RESULT_BYTES - REST_BYTES);
            return Ok(Positions::Passage(paths));
        };
        if parameters.to_measure.is_some() {
            return Err(DomainError::Invalid(
                "give either beat for a single beat or to_measure for a passage".to_owned(),
            )
            .into());
        }
        let beat = zero_based("beat", beat)?;
        let measure = MeasureIndex(range.start);
        let found = positions_of_beat(song, track, measure, voice, beat)?;
        Ok(Positions::Beat(found))
    }

    fn comparison(&self, parameters: &CompareSongs) -> Result<Comparison, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let (other_id, other_handle) = self.library.get(&parameters.other)?;
        if id == other_id {
            return Err(DomainError::Invalid(
                "compare_songs needs two different songs; open_song can open a file twice"
                    .to_owned(),
            )
            .into());
        }
        // Two calls must not wait for each other, so only one song is locked at a time.
        let song = handle.lock().song.clone();
        let other = other_handle.lock().song.clone();
        let mut comparison = compare_songs(&song, &other);
        let count = comparison.tracks.len();
        cut_to_fit(&mut comparison.tracks, MAX_RESULT_BYTES - LIST_BYTES);
        comparison.tracks_left_out = count - comparison.tracks.len();
        Ok(comparison)
    }
}
