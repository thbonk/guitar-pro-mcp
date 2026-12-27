## ADDED Requirements

### Requirement: Analyses use the current state and change nothing
Analysis tools SHALL work on the song in memory, including unsaved changes, and SHALL NOT change it.

#### Scenario: Analysis after an edit
- **WHEN** a measure is rewritten and then analysed without saving
- **THEN** the result describes the new notes
- **AND** the song has the same content as before the analysis

### Requirement: Harmony
`analyze_harmony` SHALL name the chords that sound on the beats of a track, list the most likely keys and scales with the values that support them, and list where the key changes. Among equally likely keys, major and minor SHALL come before other scales. It SHALL mark uncertain chord names. A range of measures SHALL be optional.

#### Scenario: Chord progression
- **WHEN** a track plays the chords A minor, F major, C major and G major, one per measure
- **THEN** the result names Am, F, C and G with their measures and beats
- **AND** C major and A minor are the first two keys

#### Scenario: Percussion track
- **WHEN** the track is percussion
- **THEN** the tool returns an error that says that harmony needs pitched notes

### Requirement: Structure
`analyze_structure` SHALL describe how the song is built: labelled sections, repeats with their endings, the order in which the measures play, the number of written and of sounding measures, and runs of simile marks. The play order SHALL be given as ranges and SHALL follow jumps such as D.S. al Coda. If the crate cannot follow a jump, the result SHALL say so.

#### Scenario: Verse and chorus
- **WHEN** a song consists of a verse, a chorus, the same verse and the same chorus, 8 measures each
- **THEN** the result labels the four sections A, B, A, B with their measures

#### Scenario: Repeated section
- **WHEN** measures 1 to 4 are repeated once, and the song has 8 measures
- **THEN** the play order is 1–4, 1–4, 5–8
- **AND** the song has 8 written and 12 sounding measures

### Requirement: Playability
`analyze_playability` SHALL rate how hard a track is for the fretting hand: an overall score, the hardest measures and the reasons, such as the widest stretch, position shifts per minute, barre chords, notes per second and shapes that cannot be played. On request it SHALL return a suggested fingering for a range of measures.

#### Scenario: Unplayable stretch
- **WHEN** a chord spans frets 1 to 12 with fretted notes at both ends
- **THEN** the result counts it as a shape that cannot be played and names its measure

#### Scenario: Instrument without frets
- **WHEN** the track is percussion or has no tablature
- **THEN** the tool returns an error that says that this analysis needs a fretted instrument

### Requirement: Other positions on the neck
`find_positions` SHALL find other ways to play existing notes. For a single beat it SHALL return the same notes on other strings and other voicings of the same chord. For a range of measures with up to 256 beats it SHALL return complete paths along the neck. Each option SHALL include string, fret and finger for every note, and SHALL be sorted or marked by effort.

#### Scenario: Alternatives for a chord
- **WHEN** `find_positions` is called for a beat with an open C major chord
- **THEN** the result lists playable alternatives with their effort, and marks the written version

#### Scenario: Use a position
- **WHEN** the client writes the strings and frets of an option for the same notes with `write_measures`
- **THEN** the beat has the same pitches as before

#### Scenario: Passage too long
- **WHEN** the range contains more than 256 beats with notes
- **THEN** the tool returns an error that states the limit and suggests a shorter range

### Requirement: Compare songs
`compare_songs` SHALL compare the notation of two open songs, whatever their formats. It SHALL say whether they are the same, which tracks match, and in which measures matched tracks differ. It SHALL find measures with the same music in another key.

#### Scenario: One note differs
- **WHEN** a copy of a song differs from the original in one note of track 2, measure 7
- **THEN** the result says that all other tracks are the same, and that track 2 differs in measure 7

#### Scenario: Different track order
- **WHEN** two songs have the same tracks in a different order
- **THEN** the result says that the notation is the same and shows which tracks belong together

#### Scenario: Transposed measure
- **WHEN** a measure of the second song has the same rhythm and intervals as in the first, but sounds two semitones higher
- **THEN** the result marks it as the same music transposed by 2 semitones
