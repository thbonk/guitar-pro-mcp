## ADDED Requirements

### Requirement: Export a MIDI file
`export_midi` SHALL write the song in memory, including unsaved changes, as a Standard MIDI File. The file SHALL play repeats, alternate endings and jumps in full, and SHALL contain the tempo changes. The path SHALL end in `.mid` or `.midi`.

#### Scenario: Song with a repeat
- **WHEN** a song of 8 measures repeats measures 1 to 4 once and is exported
- **THEN** the MIDI file is as long as 12 measures

#### Scenario: Tempo change
- **WHEN** the tempo changes from 120 to 90 at measure 5
- **THEN** the MIDI file contains both tempos at the matching times

#### Scenario: Too many repeats
- **WHEN** nested repeats would play more than 10,000 measures
- **THEN** the tool returns an error that states the limit, and writes no file

### Requirement: Export options
`export_midi` SHALL allow the client to choose the tracks, to include or leave out lyrics, to transpose all pitched tracks by semitones, and to set volume and pan of single tracks. These options SHALL affect only the MIDI file, not the song.

#### Scenario: Selected tracks
- **WHEN** only track 2 of a song with 4 tracks is exported
- **THEN** the MIDI file contains notes of track 2 only

#### Scenario: Transposed export
- **WHEN** a song with a guitar and a drum track is exported with a transposition of 3 semitones
- **THEN** the guitar notes are 3 semitones higher, and the drum notes are unchanged
- **AND** the song in memory is unchanged

#### Scenario: Track does not exist
- **WHEN** the list of tracks contains a track that does not exist
- **THEN** the tool returns an error that states the valid track numbers
