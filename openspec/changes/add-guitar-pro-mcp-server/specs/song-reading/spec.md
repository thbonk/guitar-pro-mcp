## ADDED Requirements

### Requirement: Song overview
`read_song` SHALL return the song's metadata, format, tempo, key and number of measures, and for each track its number, name, instrument, string tuning, capo and whether it is a percussion track. It SHALL list the measures at which something changes or is marked: time signature, key, tempo, triplet feel, repeats, alternate endings, markers and directions such as Segno or Coda.

#### Scenario: Overview of a song
- **WHEN** `read_song` is called for a song with 3 tracks, a time signature change at measure 5 and a marker at measure 9
- **THEN** the result describes the 3 tracks
- **AND** its measure list contains measures 1, 5 and 9 with what applies from there

#### Scenario: Tuning
- **WHEN** a track is a guitar in drop D tuning
- **THEN** the overview lists its open strings from string 1 to string 6 as E4, B3, G3, D3, A2, D2

### Requirement: Details on request
`read_song` SHALL return further sections only when the client asks for them: mixer settings, notation settings of the tracks, lyrics, chord diagrams, page setup, layout hints, sync points and embedded files. The overview SHALL say which of these sections have content.

#### Scenario: Request mixer settings
- **WHEN** `read_song` is called with the section `mixer`
- **THEN** the result contains volume, pan, chorus, reverb, phaser and tremolo of each track, and which tracks are muted or solo

#### Scenario: Song with a backing track
- **WHEN** `read_song` is called for a `.gp` song with an audio track, with the sections for embedded files and sync points
- **THEN** the result contains the type and size of the audio file and the name that `extract_attachment` accepts for it
- **AND** it contains the sync points with measure and tempo

#### Scenario: Layout file next to the song
- **WHEN** `song.msorlayout` exists next to `song.gp`, and the layout section is requested
- **THEN** the result contains the layout hints, and says whether the layout file still matches the song file

### Requirement: Read measures
`read_measures` SHALL return the music of one track for a range of 1 to 32 measures, 8 by default. The result SHALL be ordered by measure, voice and beat, and SHALL leave out every attribute that has its default value. Measures without notes SHALL be marked as rests, and measures with a simile mark SHALL show the mark instead of notes.

#### Scenario: Read a range
- **WHEN** `read_measures` is called for track 1 from measure 5 with a count of 4
- **THEN** the result contains measures 5 to 8 with their voices and beats

#### Scenario: Range reaches past the end
- **WHEN** the song has 10 measures and 8 measures are requested from measure 7
- **THEN** the result contains measures 7 to 10 and says that the song ends there

#### Scenario: Start past the end
- **WHEN** the song has 10 measures and measures are requested from measure 11
- **THEN** the tool returns an error that states the number of measures

#### Scenario: Pitches on request
- **WHEN** pitches are requested for a guitar with a capo at fret 2, and the note is on string 1 at fret 0
- **THEN** the note shows the pitch F#4

### Requirement: Complete musical content
The beats and notes SHALL show every musical attribute that the crate reads.

- **Beat:** duration, dots, tuplet, rest, text, chord name, syllables, strokes, arpeggio, pick direction, rasgueado, fade-in, vibrato, tapping, slapping and popping, tremolo bar, octave shift, crescendo and decrescendo, slur, beat of grace notes, and changes of tempo, instrument and mixer.
- **Note:** string and fret, or percussion key; tie, dead note, ghost note, accents, dynamics, let ring, palm mute, staccato, vibrato, hammer-on and pull-off, slides, bend, harmonics, grace note, trill, tremolo picking, fingering of both hands and ornament.

#### Scenario: Every attribute is visible
- **WHEN** a test song that uses every listed attribute once is read
- **THEN** each attribute appears in the result with the value from the song

#### Scenario: Percussion
- **WHEN** a drum track contains a bass drum and a snare note
- **THEN** the notes show the General MIDI percussion keys 36 and 38 with their names, instead of a string and a fret

### Requirement: Same form for reading and writing
The beats that `read_measures` returns SHALL be valid input for `write_measures`. Writing them back unchanged SHALL NOT change the song, including attributes that the beat form does not show.

#### Scenario: Write back what was read
- **WHEN** all measures of a song are read and written back unchanged
- **THEN** the song in memory is identical to the song before
