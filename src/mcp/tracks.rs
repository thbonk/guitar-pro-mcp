//
//   tracks.rs
//   guitar_pro_mcp::mcp::tracks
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

//! Tools that change the properties of a song and its tracks.

use std::collections::BTreeMap;

use guitarpro::edit::merge_tracks::{BarTake, MergePlan, MergeRequest};
use guitarpro::{PageSetup, Song, Track};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GuitarProServer;
use super::blocking::run_blocking;
use super::error::ToolError;
use super::output::{MAX_RESULT_BYTES, cut_to_fit, reply};
use super::overview::{Overview, TrackOverview};
use super::songs::{TrackParameters, Tuning};
use super::strict::Strict;
use crate::domain::create::{MAX_FRETS, MAX_LEVEL, add_track, check_range, check_tempo};
use crate::domain::edit::edit;
use crate::domain::edit::song::{PageElement, SongText, set_text};
use crate::domain::edit::tracks::{
    self, Moved, own_channel, semitones, set_frets, set_instrument, set_tuning,
};
use crate::domain::names::{parse_color, parse_instrument};
use crate::domain::numbers::{TrackIndex, measure_range};
use crate::domain::{Document, DomainError, SongId};
use crate::storage::FileKind;

/// Room for everything but the list in a result.
const REST_BYTES: usize = 2_000;

/// Properties that are not given stay as they are. An empty text clears a property.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateSong {
    /// Song id from open_song or create_song.
    song: String,
    /// Title of the song.
    title: Option<String>,
    /// Subtitle.
    subtitle: Option<String>,
    /// Name of the artist.
    artist: Option<String>,
    /// Name of the album.
    album: Option<String>,
    /// Author of the words.
    words: Option<String>,
    /// Author of the music.
    music: Option<String>,
    /// Copyright notice.
    copyright: Option<String>,
    /// Who wrote the tablature.
    transcriber: Option<String>,
    /// Instructions for playing.
    instructions: Option<String>,
    /// Further notices, one per line.
    notices: Option<Vec<String>>,
    /// Quarter notes per minute at the start, 1 to 999. update_measures changes it later on.
    tempo: Option<i64>,
    /// Such as "Allegro".
    tempo_name: Option<String>,
    /// Whether the score shows the tempo.
    show_tempo: Option<bool>,
    /// Size and texts of the printed page.
    page_setup: Option<PageParameters>,
}

/// Lengths are in millimetres.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PageParameters {
    /// Default 210.
    width: Option<u16>,
    /// Default 297.
    height: Option<u16>,
    /// Left margin.
    margin_left: Option<u16>,
    /// Right margin.
    margin_right: Option<u16>,
    /// Top margin.
    margin_top: Option<u16>,
    /// Bottom margin.
    margin_bottom: Option<u16>,
    /// Size of the score, 1.0 is normal.
    scale: Option<f32>,
    /// Texts to change.
    #[serde(default)]
    texts: Vec<PageTextParameters>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PageTextParameters {
    /// Which text.
    element: PageElement,
    /// Such as "Words by %words%"; the name of a property between % stands for its value.
    text: Option<String>,
    /// Whether the page shows it.
    shown: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddTrack {
    /// Song id from open_song or create_song.
    song: String,
    /// The new track.
    track: TrackParameters,
    /// Number of the new track. Default: after the last one.
    position: Option<usize>,
}

/// Properties that are not given stay as they are.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateTrack {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// New name.
    name: Option<String>,
    /// Abbreviation in front of the staves.
    short_name: Option<String>,
    /// General MIDI name or number.
    instrument: Option<String>,
    /// New tuning; notes keep their string and fret and sound different.
    tuning: Option<Tuning>,
    /// Fret of the capo, 0 for none.
    capo: Option<u8>,
    /// Number of frets.
    frets: Option<u8>,
    /// Colour such as "#ff0000".
    color: Option<String>,
    /// 0 to 127, like the other effects.
    volume: Option<u8>,
    /// 0 (left) to 127 (right).
    pan: Option<u8>,
    /// Chorus effect.
    chorus: Option<u8>,
    /// Reverb effect.
    reverb: Option<u8>,
    /// Phaser effect.
    phaser: Option<u8>,
    /// Tremolo effect.
    tremolo: Option<u8>,
    /// Silence the track.
    mute: Option<bool>,
    /// Play only this track and other solo tracks.
    solo: Option<bool>,
    /// Show the track in the score.
    visible: Option<bool>,
    /// Show the tablature staff.
    tablature: Option<bool>,
    /// Show the staff with standard notation.
    standard_notation: Option<bool>,
    /// Show stems and beams in the tablature.
    show_rhythm: Option<bool>,
    /// Show the tuning.
    show_tuning: Option<bool>,
    /// Show chord diagrams below the staff.
    diagrams_below: Option<bool>,
    /// List all chord diagrams at the start.
    diagram_list: Option<bool>,
    /// Show chord diagrams in the score.
    diagrams_in_score: Option<bool>,
    /// Let all notes ring.
    auto_let_ring: Option<bool>,
    /// Strum all chords.
    auto_brush: Option<bool>,
    /// Extend stems into the tablature.
    extend_rhythm: Option<bool>,
    /// Twelve-string guitar.
    twelve_string: Option<bool>,
    /// Banjo with a short fifth string.
    banjo: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveTracks {
    /// Song id from open_song or create_song.
    song: String,
    /// Numbers of the tracks to remove.
    tracks: Vec<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReorderTracks {
    /// Song id from open_song or create_song.
    song: String,
    /// The present numbers of all tracks in their new order.
    order: Vec<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MergeTracks {
    /// Song id from open_song or create_song.
    song: String,
    /// Number of the track whose instrument and tuning the new track gets.
    first: usize,
    /// Number of the other track.
    second: usize,
    /// Name of the new track. Default: both names.
    name: Option<String>,
    /// Choices for measures. Without a choice, a measure comes from the first track, or from the
    /// second if the first is silent.
    #[serde(default)]
    choices: Vec<MergeChoice>,
    /// Only show what the measures hold.
    #[serde(default)]
    preview: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MergeChoice {
    /// First measure.
    from: usize,
    /// Last measure. Default: the first one.
    to: Option<usize>,
    /// Which track to take the notes from.
    take: Take,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Take {
    First,
    Second,
    Both,
}

#[derive(Debug, Serialize)]
struct SongChanged {
    song: String,
    #[serde(flatten)]
    overview: Overview,
}

#[derive(Debug, Serialize)]
struct TrackChanged {
    song: String,
    #[serde(flatten)]
    track: TrackOverview,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct TracksMoved {
    song: String,
    /// The tracks that are left, in their new order.
    tracks: Vec<MovedTrack>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct MovedTrack {
    track: usize,
    was: usize,
    name: String,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Merged {
    Preview(MergePreview),
    Done(MergeDone),
}

#[derive(Debug, Serialize)]
struct MergePreview {
    /// Measures in which both tracks play.
    both_play: Vec<BothPlay>,
    /// Notes of the second track move to other strings.
    second_changes_strings: bool,
    /// Notes of the second track that no string of the first track reaches.
    unreachable_notes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[derive(Debug, Serialize)]
struct BothPlay {
    measure: usize,
    both_fit: bool,
}

#[derive(Debug, Serialize)]
struct MergeDone {
    song: String,
    /// Number of the new track.
    track: usize,
    dropped_notes: usize,
    /// Ties that became plain notes, because the measure before comes from the other track.
    untied_notes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[tool_router(router = track_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// Change title, artist, other metadata, the initial tempo or the page setup.
    #[tool(annotations(
        title = "Update song",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn update_song(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<UpdateSong>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.change_song(&parameters)).await)
    }

    /// Add a track with rests in every measure. write_measures fills it with notes.
    #[tool(annotations(title = "Add track", read_only_hint = false, destructive_hint = false))]
    async fn add_track(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<AddTrack>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.new_track(parameters)).await)
    }

    /// Change name, instrument, tuning, mixer or display settings of a track.
    #[tool(annotations(
        title = "Update track",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn update_track(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<UpdateTrack>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.change_track(&parameters)).await)
    }

    /// Remove tracks from a song. The others move up; the result shows the new numbers.
    #[tool(annotations(
        title = "Remove tracks",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn remove_tracks(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<RemoveTracks>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.drop_tracks(&parameters)).await)
    }

    /// Put the tracks of a song into a new order.
    #[tool(annotations(
        title = "Reorder tracks",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn reorder_tracks(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<ReorderTracks>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.sort_tracks(&parameters)).await)
    }

    /// Combine two tracks into a new one after the last track; both originals stay. Use `preview`
    /// first to see in which measures both play.
    #[tool(annotations(
        title = "Merge tracks",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn merge_tracks(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<MergeTracks>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.combine_tracks(&parameters)).await)
    }
}

impl GuitarProServer {
    fn change_song(&self, parameters: &UpdateSong) -> Result<SongChanged, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        edit(&mut document, |song| parameters.apply(song))?;
        Ok(SongChanged {
            song: id.to_string(),
            overview: Overview::new(&document.song),
        })
    }

    fn new_track(&self, parameters: AddTrack) -> Result<TrackChanged, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let count = document.song.tracks.len();
        let position = parameters.position.unwrap_or(count + 1);
        if !(1..=count + 1).contains(&position) {
            return Err(DomainError::Invalid(format!(
                "the position must be 1 to {}, not {position}",
                count + 1
            ))
            .into());
        }
        let track = parameters.track.into_track()?;
        edit(&mut document, |song| add_track(song, &track, position - 1))?;
        document.tracks_changed = true;
        Ok(TrackChanged::new(id, &document.song, position, Vec::new()))
    }

    fn change_track(&self, parameters: &UpdateTrack) -> Result<TrackChanged, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let track = TrackIndex::from_number(&document.song, parameters.track)?;
        let notes = edit(&mut document, |song| parameters.apply(song, track))?;
        Ok(TrackChanged::new(
            id,
            &document.song,
            parameters.track,
            notes,
        ))
    }

    fn drop_tracks(&self, parameters: &RemoveTracks) -> Result<TracksMoved, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let removed = track_indices(&document.song, &parameters.tracks)?;
        let (moved, notes) = edit(&mut document, |song| tracks::remove(song, &removed))?;
        document.tracks_changed = true;
        Ok(TracksMoved::new(id, &document.song, &moved, notes))
    }

    fn sort_tracks(&self, parameters: &ReorderTracks) -> Result<TracksMoved, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let order = track_indices(&document.song, &parameters.order)?;
        let moved = edit(&mut document, |song| tracks::reorder(song, &order))?;
        document.tracks_changed = true;
        Ok(TracksMoved::new(id, &document.song, &moved, Vec::new()))
    }

    fn combine_tracks(&self, parameters: &MergeTracks) -> Result<Merged, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let first = TrackIndex::from_number(&document.song, parameters.first)?;
        let second = TrackIndex::from_number(&document.song, parameters.second)?;
        let voices = most_voices(&document);
        if parameters.preview {
            let plan = tracks::preview_merge(&document.song, first, second, voices)?;
            return Ok(Merged::Preview(MergePreview::new(&plan)));
        }
        let name = parameters.name.clone().unwrap_or_else(|| {
            let name = |track: TrackIndex| &document.song.tracks[track.0].name;
            format!("{} + {}", name(first), name(second))
        });
        let request = MergeRequest {
            first: first.0,
            second: second.0,
            takes: takes(&document.song, &parameters.choices)?,
            name,
            voice_limit: voices,
        };
        let outcome = edit(&mut document, |song| tracks::merge(song, &request))?;
        document.tracks_changed = true;
        Ok(Merged::Done(MergeDone {
            song: id.to_string(),
            track: outcome.track + 1,
            dropped_notes: outcome.dropped_notes,
            untied_notes: outcome.untied_notes,
            note: outcome.shared_channel.then(|| {
                "no MIDI channel is free, so the new track shares its sound settings with another track"
                    .to_owned()
            }),
        }))
    }
}

impl UpdateSong {
    fn apply(&self, song: &mut Song) -> Result<(), DomainError> {
        for (which, text) in [
            (SongText::Title, &self.title),
            (SongText::Subtitle, &self.subtitle),
            (SongText::Artist, &self.artist),
            (SongText::Album, &self.album),
            (SongText::Words, &self.words),
            (SongText::Music, &self.music),
            (SongText::Copyright, &self.copyright),
            (SongText::Transcriber, &self.transcriber),
            (SongText::Instructions, &self.instructions),
            (SongText::TempoName, &self.tempo_name),
        ] {
            if let Some(text) = text {
                set_text(song, which, text);
            }
        }
        if let Some(notices) = &self.notices {
            song.notice.clone_from(notices);
        }
        if let Some(tempo) = self.tempo {
            song.tempo = check_tempo(tempo)?;
        }
        if let Some(show) = self.show_tempo {
            song.hide_tempo = !show;
        }
        match &self.page_setup {
            Some(page) => page.apply(&mut song.page_setup),
            None => Ok(()),
        }
    }
}

impl PageParameters {
    fn apply(&self, setup: &mut PageSetup) -> Result<(), DomainError> {
        if self.width == Some(0) || self.height == Some(0) {
            return Err(DomainError::Invalid(
                "the width and height of the page must be at least 1".to_owned(),
            ));
        }
        if let Some(scale) = self.scale
            && !(scale.is_finite() && scale > 0.0)
        {
            return Err(DomainError::Invalid(format!(
                "the scale must be greater than 0, not {scale}"
            )));
        }
        set(&mut setup.page_size.x, self.width);
        set(&mut setup.page_size.y, self.height);
        set(&mut setup.page_margin.left, self.margin_left);
        set(&mut setup.page_margin.right, self.margin_right);
        set(&mut setup.page_margin.top, self.margin_top);
        set(&mut setup.page_margin.bottom, self.margin_bottom);
        set(&mut setup.score_size_proportion, self.scale);
        for change in &self.texts {
            if let Some(text) = &change.text {
                change.element.text(setup).clone_from(text);
            }
            if let Some(shown) = change.shown {
                change.element.show(setup, shown);
            }
        }
        Ok(())
    }
}

impl UpdateTrack {
    fn apply(&self, song: &mut Song, index: TrackIndex) -> Result<Vec<String>, DomainError> {
        let mut notes = Vec::new();
        if let Some(instrument) = &self.instrument {
            notes.extend(set_instrument(song, index, parse_instrument(instrument)?)?);
        }
        notes.extend(self.set_mixer(song, index)?);
        // Instrument and mixer have the same note.
        notes.dedup();
        let track = &mut song.tracks[index.0];
        if let Some(name) = &self.name {
            track.name.clone_from(name);
        }
        if let Some(name) = &self.short_name {
            track.short_name.clone_from(name);
        }
        if let Some(tuning) = &self.tuning {
            notes.extend(set_tuning(track, &tuning.pitches()?)?);
        }
        if let Some(frets) = self.frets {
            set_frets(track, frets)?;
        }
        if let Some(capo) = self.capo {
            notes.extend(set_capo(track, capo)?);
        }
        if let Some(color) = &self.color {
            track.color = parse_color(color)?;
        }
        self.set_display(track);
        Ok(notes)
    }

    fn set_mixer(&self, song: &mut Song, track: TrackIndex) -> Result<Option<String>, DomainError> {
        let levels = [
            ("the volume", self.volume),
            ("the pan", self.pan),
            ("the chorus", self.chorus),
            ("the reverb", self.reverb),
            ("the phaser", self.phaser),
            ("the tremolo", self.tremolo),
        ];
        if levels.iter().all(|(_, level)| level.is_none()) {
            return Ok(None);
        }
        for (name, level) in levels {
            if let Some(level) = level {
                check_range(name, level, 0..=MAX_LEVEL)?;
            }
        }
        let (channel, note) = own_channel(song, track);
        let targets = [
            &mut channel.volume,
            &mut channel.balance,
            &mut channel.chorus,
            &mut channel.reverb,
            &mut channel.phaser,
            &mut channel.tremolo,
        ];
        for (target, (_, level)) in targets.into_iter().zip(levels) {
            set(target, level.and_then(|level| i8::try_from(level).ok()));
        }
        Ok(note)
    }

    fn set_display(&self, track: &mut Track) {
        let settings = &mut track.settings;
        for (target, value) in [
            (&mut track.mute, self.mute),
            (&mut track.solo, self.solo),
            (&mut track.visible, self.visible),
            (&mut track.indicate_tuning, self.show_tuning),
            (&mut track.twelve_stringed_guitar_track, self.twelve_string),
            (&mut track.banjo_track, self.banjo),
            (&mut settings.tablature, self.tablature),
            (&mut settings.notation, self.standard_notation),
            (&mut settings.show_rhythm, self.show_rhythm),
            (&mut settings.diagram_are_below, self.diagrams_below),
            (&mut settings.diagram_list, self.diagram_list),
            (&mut settings.diagram_in_score, self.diagrams_in_score),
            (&mut settings.auto_let_ring, self.auto_let_ring),
            (&mut settings.auto_brush, self.auto_brush),
            (&mut settings.extend_rhythmic, self.extend_rhythm),
        ] {
            set(target, value);
        }
    }
}

impl TrackChanged {
    fn new(id: SongId, song: &Song, number: usize, notes: Vec<String>) -> Self {
        Self {
            song: id.to_string(),
            track: TrackOverview::new(song, number, &song.tracks[number - 1]),
            notes,
        }
    }
}

impl TracksMoved {
    fn new(id: SongId, song: &Song, moved: &Moved, mut notes: Vec<String>) -> Self {
        let mut tracks: Vec<_> = (1..)
            .zip(moved)
            .filter_map(|(was, position)| {
                position.map(|position| MovedTrack {
                    track: position + 1,
                    was,
                    name: song.tracks[position].name.clone(),
                })
            })
            .collect();
        tracks.sort_by_key(|track| track.track);
        if cut_to_fit(&mut tracks, MAX_RESULT_BYTES - REST_BYTES) {
            notes.push("not all tracks are shown; read_song shows them".to_owned());
        }
        Self {
            song: id.to_string(),
            tracks,
            notes,
        }
    }
}

impl MergePreview {
    fn new(plan: &MergePlan) -> Self {
        let bars = (1..).zip(&plan.bars);
        let mut both_play: Vec<_> = bars
            .filter(|(_, bar)| bar.conflict())
            .map(|(measure, bar)| BothPlay {
                measure,
                both_fit: bar.both_fit,
            })
            .collect();
        let count = both_play.len();
        let cut = cut_to_fit(&mut both_play, MAX_RESULT_BYTES - REST_BYTES);
        Self {
            both_play,
            second_changes_strings: plan.refret,
            unreachable_notes: plan
                .bars
                .iter()
                .map(|bar| usize::from(bar.out_of_range))
                .sum(),
            note: cut
                .then(|| format!("both tracks play in {count} measures; only the first are shown")),
        }
    }
}

fn set<T>(target: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *target = value;
    }
}

/// Moves the capo. The note says how the track sounds now.
fn set_capo(track: &mut Track, capo: u8) -> Result<Option<String>, DomainError> {
    if track.percussion_track {
        return Err(DomainError::Invalid(
            "a percussion track has no capo".to_owned(),
        ));
    }
    let frets = if track.fret_count == 0 {
        MAX_FRETS
    } else {
        track.fret_count
    };
    check_range("the capo", capo, 0..=frets - 1)?;
    let difference = i32::from(capo) - track.offset;
    track.offset = capo.into();
    Ok((difference != 0).then(|| {
        format!(
            "because of the capo, all strings now sound {}",
            semitones(difference)
        )
    }))
}

fn track_indices(song: &Song, numbers: &[usize]) -> Result<Vec<TrackIndex>, DomainError> {
    let numbers = numbers.iter();
    numbers
        .map(|&number| TrackIndex::from_number(song, number))
        .collect()
}

/// How many voices a measure can have in the file the song comes from.
fn most_voices(document: &Document) -> usize {
    match document.source.as_ref().map(|source| source.format.kind()) {
        Some(FileKind::Gp3 | FileKind::Gp4) => 1,
        Some(FileKind::Gp5) => 2,
        _ => 4,
    }
}

/// The choices by zero-based measure.
fn takes(song: &Song, choices: &[MergeChoice]) -> Result<BTreeMap<usize, BarTake>, DomainError> {
    let mut takes = BTreeMap::new();
    for choice in choices {
        let range = measure_range(song, choice.from, choice.to)?;
        let take = match choice.take {
            Take::First => BarTake::First,
            Take::Second => BarTake::Second,
            Take::Both => BarTake::Both,
        };
        takes.extend(range.map(|bar| (bar, take)));
    }
    Ok(takes)
}
