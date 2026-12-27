## ADDED Requirements

### Requirement: Set chords
`set_chords` SHALL place chord symbols on beats of a track, each addressed by measure, voice and beat, and SHALL remove them again. A chord name SHALL consist of a root, one of the chord types the crate knows, and an optional bass note, for example `Dm7/A`. An entry without a name SHALL remove the chord on that beat. The client SHALL be able to remove all chords of the track first.

#### Scenario: Chords over a verse
- **WHEN** `set_chords` places `Am`, `F`, `C` and `G/B` on the first beats of measures 1 to 4
- **THEN** `read_measures` shows these names on these beats

#### Scenario: Unknown chord type
- **WHEN** a chord is named `Cfoo`
- **THEN** the error names the entry and lists the known chord types
- **AND** no chord of the call is placed

#### Scenario: Beat does not exist
- **WHEN** an entry addresses beat 9 of a measure with 8 beats
- **THEN** the error names the measure and says that beats 1 to 8 are valid

#### Scenario: Percussion track
- **WHEN** the track is percussion
- **THEN** the tool returns an error, and the song is unchanged

### Requirement: Chord diagrams
`set_chords` SHALL accept a diagram for a chord: one fret per string from string 1 on, with a marker for strings that are not played, and optionally the first fret shown. Without a diagram, only the name SHALL be shown. Diagrams that no beat uses any more SHALL be removed from the song.

#### Scenario: Chord with a diagram
- **WHEN** `Am` is placed with the frets 0, 1, 2, 2, 0 and string 6 not played
- **THEN** `read_song` shows this diagram in its chord section
- **AND** the diagram is still there after saving as `.gp5` and `.gp` and opening the files again

#### Scenario: Wrong number of strings
- **WHEN** a diagram for a six-string guitar has five entries
- **THEN** the tool returns an error that states the number of strings of the track

### Requirement: Set lyrics
`set_lyrics` SHALL set up to 5 lyric lines of a track. Each line SHALL have a text and the measure it starts at. Words SHALL be separated by spaces and syllables by hyphens, as in Guitar Pro, and each syllable SHALL go to the next beat that plays a note. An empty text SHALL remove the line.

#### Scenario: Syllables on beats
- **WHEN** line 1 is set to `Hel-lo world` from measure 2, which has three quarter notes and a rest
- **THEN** `read_measures` shows `Hel-`, `lo` and `world` on the three notes of measure 2

#### Scenario: More syllables than notes
- **WHEN** the text has 10 syllables and only 8 notes follow
- **THEN** the lyrics are set, and the result says that 2 syllables have no note

#### Scenario: Remove lyrics
- **WHEN** a line is set to an empty text
- **THEN** its syllables are gone from all beats, and other lines are unchanged

### Requirement: Copy lyrics between tracks
`copy_lyrics` SHALL copy the lyrics of one track to one or more others. Each syllable SHALL go to the beat of the target that sounds at the same time.

#### Scenario: Tracks with different rhythms
- **WHEN** lyrics are copied from a vocal track in eighth notes to a guitar track in quarter notes
- **THEN** each syllable is on the beat of the guitar track that sounds at its time
- **AND** the result says how many syllables were copied, joined and dropped

#### Scenario: Source without lyrics
- **WHEN** the source track has no lyrics
- **THEN** the tool returns an error that names the track
