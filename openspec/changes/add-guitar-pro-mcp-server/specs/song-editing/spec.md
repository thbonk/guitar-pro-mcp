## ADDED Requirements

### Requirement: Edits happen in memory and as a whole
Editing tools SHALL change only the song in memory; files SHALL change only through `save_song`. An edit SHALL be applied completely or not at all. Edits of the same song SHALL be applied one after the other, even if the client sends them at the same time.

#### Scenario: File stays unchanged until saving
- **WHEN** an open song is edited
- **THEN** its file is unchanged, and `list_songs` shows unsaved changes

#### Scenario: One part of an edit is invalid
- **WHEN** `write_measures` receives five measures and the third is invalid
- **THEN** the tool returns an error, and none of the five measures is changed

#### Scenario: Simultaneous edits
- **WHEN** a client sends 20 edits of different measures of one song without waiting for the answers
- **THEN** the song contains all 20 changes

### Requirement: Songs stay consistent
After every edit, all tracks SHALL have the same number of measures, and the numbering, the start positions and the MIDI channels SHALL be correct, so that the song can be saved and opened again with the same content.

#### Scenario: Save after a structural change
- **WHEN** measures are inserted and removed, tracks are added, removed, merged and reordered, and the song is saved as `.gp5` and as `.gp`
- **THEN** both files can be opened, and their tracks and measures match the song in memory

### Requirement: Update song properties
`update_song` SHALL change title, subtitle, artist, album, words, music, copyright, transcriber, instructions, notices, tempo, tempo name, tempo visibility and page setup. It SHALL change only the given properties. An empty text SHALL clear a property.

#### Scenario: Change some properties
- **WHEN** `update_song` is called with a new title and an empty artist
- **THEN** the title is replaced and the artist is cleared
- **AND** all other properties stay as they are

#### Scenario: Tempo out of range
- **WHEN** the tempo is 0 or cannot be stored in a Guitar Pro file
- **THEN** the tool returns an error that states the valid range

### Requirement: Add tracks
`add_track` SHALL add a track with rests in every measure and return its number. The client SHALL be able to set name, instrument, string tuning, capo, number of frets, colour, volume, pan and position. The instrument SHALL be a General MIDI name or number, or percussion. The tuning SHALL be the name of a common tuning or a list of 1 to 10 pitches from string 1 on.

#### Scenario: Bass track
- **WHEN** `add_track` is called with the name "Bass", an electric bass and a four-string bass tuning
- **THEN** the song has one more track with four strings and as many measures as the other tracks

#### Scenario: Drum track
- **WHEN** `add_track` is called for percussion
- **THEN** the track plays on the MIDI percussion channel, and `write_measures` accepts percussion keys for it

#### Scenario: Unknown tuning
- **WHEN** the tuning name is not known
- **THEN** the tool returns an error that lists the known names and explains the list of pitches

### Requirement: Update tracks
`update_track` SHALL change the name, short name, instrument, tuning, capo, number of frets, colour, mixer settings, mute, solo, visibility and notation settings of a track. It SHALL change only the given properties. A new tuning SHALL keep strings and frets, so that the notes sound different; the result SHALL say so.

#### Scenario: Change the tuning
- **WHEN** the tuning of a guitar track changes from standard to drop D
- **THEN** all notes keep their string and fret
- **AND** the result says that notes on string 6 now sound two semitones lower

#### Scenario: Fewer strings than needed
- **WHEN** the new tuning has six strings and the track has notes on string 7
- **THEN** the tool returns an error that names the first measure with such a note

### Requirement: Remove and reorder tracks
`remove_tracks` SHALL remove one or more tracks, but never all of them. `reorder_tracks` SHALL put the tracks in a new order that names every track once. Both SHALL return the new track numbers.

#### Scenario: Removed track carries tempo changes
- **WHEN** a track is removed whose beats hold the song's tempo changes
- **THEN** the tempo changes are kept on another track, and the result says so

#### Scenario: Removed track carries the lyrics
- **WHEN** the track that the song's lyrics belong to is removed
- **THEN** the result says that the lyrics were removed too

#### Scenario: Remove all tracks
- **WHEN** `remove_tracks` is called with every track
- **THEN** the tool returns an error, and the song is unchanged

#### Scenario: Incomplete order
- **WHEN** `reorder_tracks` is called for a song with 4 tracks and the order names only 3
- **THEN** the tool returns an error that names the missing track

### Requirement: Merge tracks
`merge_tracks` SHALL add a new track that combines two tracks and SHALL keep both originals. For each measure the client SHALL be able to choose the first track, the second track or both. Without a choice, the measure SHALL come from the first track, or from the second if the first is silent. A preview SHALL show what each measure holds without changing the song.

#### Scenario: Preview
- **WHEN** `merge_tracks` is called with `preview`
- **THEN** the result lists the measures in which both tracks play, and whether both fit
- **AND** the song is unchanged

#### Scenario: Merge
- **WHEN** two guitar tracks are merged and measures 9 to 16 are set to take both
- **THEN** the song has a new track with the notes of both tracks in these measures
- **AND** the result gives the number of the new track and how many notes were dropped

#### Scenario: Drums and guitar
- **WHEN** one track is percussion and the other is not
- **THEN** the tool returns an error, and the song is unchanged

### Requirement: Insert and remove measures
`insert_measures` SHALL insert empty measures, or copies of existing measures, before or after any measure, in all tracks. `remove_measures` SHALL remove a range of measures from all tracks, but never all measures. Tempo, time signature and key of the remaining measures SHALL stay the same.

#### Scenario: Insert empty measures
- **WHEN** 2 measures are inserted before measure 5 of a song in 3/4
- **THEN** measures 5 and 6 are empty and in 3/4, and the former measure 5 is measure 7

#### Scenario: Repeat a section
- **WHEN** copies of measures 1 to 4 are inserted at the end of the song
- **THEN** every track ends with the notes of measures 1 to 4

#### Scenario: Removed measure changes the tempo
- **WHEN** measure 5 changes the tempo to 140 and is removed
- **THEN** the measure that follows it still plays at 140

#### Scenario: Removed measure belongs to a repeat
- **WHEN** a measure that starts or ends a repeat is removed
- **THEN** the result warns that the repeat is incomplete

### Requirement: Update measures
`update_measures` SHALL change properties of one or more measures: time signature, key, tempo, triplet feel, repeat start, repeat end with the number of times the section plays in total, alternate endings, marker, directions, double bar and free time. A new time signature that existing beats do not fit SHALL be refused unless the client sets `allow_incomplete`.

#### Scenario: Repeat with two endings
- **WHEN** measure 1 starts a repeat, measure 4 is ending 1 and ends the repeat, and measure 5 is ending 2
- **THEN** `analyze_structure` gives the play order 1, 2, 3, 4, 1, 2, 3, 5

#### Scenario: Number of repeats
- **WHEN** a repeat end is set to play the section 3 times in total
- **THEN** the measures of the section sound 3 times

#### Scenario: Time signature does not fit the beats
- **WHEN** a measure with four quarter notes is changed to 3/4 without `allow_incomplete`
- **THEN** the tool returns an error that names the track and the measure

### Requirement: Write measures
`write_measures` SHALL replace the beats of one voice in up to 64 measures of a track. Measures and voices that are not listed SHALL stay as they are. It SHALL check that strings, frets, percussion keys and durations are valid for the track, and that the beats fill the measure exactly unless the client sets `allow_incomplete`. Beats that equal the existing beats SHALL keep attributes that the beat form does not show.

#### Scenario: Write a riff
- **WHEN** measure 1 of a guitar track is written with eight eighth notes
- **THEN** `read_measures` returns these eight notes, and all other measures are unchanged

#### Scenario: Beats do not fill the measure
- **WHEN** a 4/4 measure is written with three quarter notes
- **THEN** the error names the measure and the voice, and says that a quarter note is missing

#### Scenario: Note on a missing string
- **WHEN** a note uses string 7 on a six-string guitar
- **THEN** the error names the measure, voice and beat, and says that strings 1 to 6 are valid

#### Scenario: Clear a voice
- **WHEN** a voice is written with an empty list of beats
- **THEN** voice 1 becomes a rest that fills the measure, and any other voice is removed

### Requirement: Simile marks
`apply_simile_marks` SHALL replace measures that repeat the music before them by simile marks, and SHALL replace simile marks by the notes they stand for when asked to expand them.

#### Scenario: Mark repeated measures
- **WHEN** measures 2 to 4 of a track equal measure 1 and marks are applied
- **THEN** measures 2 to 4 carry a simile mark, and the result lists them

#### Scenario: Expand marks
- **WHEN** the marks of the same track are expanded
- **THEN** measures 2 to 4 contain the notes of measure 1 again

### Requirement: Add fingering
`add_fingering` SHALL write suggested fingers of the left hand into the notes of a track or a range of measures. It SHALL keep existing fingerings unless the client asks to replace them.

#### Scenario: Keep existing fingering
- **WHEN** some notes already have a fingering and `add_fingering` is called without `replace`
- **THEN** these notes keep it, the other fretted notes get one, and the result gives the number of changed notes

#### Scenario: Track without frets
- **WHEN** the track is percussion
- **THEN** the tool returns an error that says that fingering needs a fretted instrument
