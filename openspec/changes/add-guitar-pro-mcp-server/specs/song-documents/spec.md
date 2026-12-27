## ADDED Requirements

### Requirement: List songs
`list_songs` SHALL list the files in the workspace that the server can open, including those in subfolders, and the songs that are open. For a file it SHALL give the path, the format and the size. For an open song it SHALL give the song id, the title, the source file and whether it has unsaved changes. The file list SHALL be sorted by path, limited to 200 entries, and SHALL be filterable by folder and by part of the name.

#### Scenario: Files and open songs
- **WHEN** the workspace contains `a.gp5` and `live/b.gp`, and `a.gp5` is open with unsaved changes
- **THEN** the result lists both files
- **AND** it lists the open song with its id, its source `a.gp5` and the unsaved changes

#### Scenario: Files that are left out
- **WHEN** the workspace contains hidden folders, symbolic links to places outside, and `.xml` files that are not MusicXML
- **THEN** none of them appear in the list

#### Scenario: More files than the limit
- **WHEN** 250 files match
- **THEN** the result contains the first 200, states that 250 match, and names the filters

### Requirement: Open songs
`open_song` SHALL read Guitar Pro 3, 4 and 5 files, Guitar Pro 6 files (`.gpx`), files of Guitar Pro 7 and later (`.gp`), MuseScore 4 files (`.mscz`), MusicXML files (partwise and timewise) and the crate's score JSON (`.score`, `.msor`). It SHALL recognise the format from the content, not from the file name. It SHALL return a song id, an overview of the song, and a list of everything that could not be taken over from the file.

#### Scenario: Every supported format
- **WHEN** `open_song` is called with a file of each supported format
- **THEN** each call returns a song id and an overview with format, title, artist, tempo, number of measures and tracks

#### Scenario: Misleading file name
- **WHEN** a Guitar Pro 5 file is named `song.gp4`
- **THEN** it is opened as Guitar Pro 5

#### Scenario: Unsupported file
- **WHEN** the file is compressed MusicXML (`.mxl`), a Guitar Pro clipboard file, or a Guitar Pro 2 file
- **THEN** the error names the detected kind of file if it is known, and lists the supported formats

#### Scenario: File is already open
- **WHEN** `open_song` is called for a file that is already open
- **THEN** it returns the existing song id and says whether the song has unsaved changes
- **AND** the song in memory stays as it is

#### Scenario: Content that cannot be imported
- **WHEN** a MuseScore or MusicXML file contains elements the crate cannot convert
- **THEN** the result lists these elements with their number

### Requirement: Create songs
`create_song` SHALL create a song in memory and return its id. Title, artist, tempo, time signature, key, number of measures and tracks SHALL be optional. Without them the song SHALL have one six-string guitar in standard tuning and 4 empty measures in 4/4 at 120 beats per minute.

#### Scenario: Default song
- **WHEN** `create_song` is called without parameters
- **THEN** it returns the id of a song with the default content
- **AND** no file is written

#### Scenario: New song in every Guitar Pro format
- **WHEN** a song is created with a guitar, a bass and a drum track, filled with notes, and saved as `.gp3`, `.gp4`, `.gp5`, `.gpx` and `.gp`
- **THEN** each file can be opened again and has the same tracks, tunings, tempo and notes

### Requirement: Limited number of open songs
The server SHALL keep at most 16 songs open and SHALL NOT close a song on its own.

#### Scenario: Limit reached
- **WHEN** 16 songs are open and another one is opened or created
- **THEN** the tool returns an error that lists the open songs and refers to `close_song`

### Requirement: Save songs
`save_song` SHALL write a song to a file, including all changes made since it was opened. Without a path it SHALL use the source file. The file extension SHALL decide the format. If the format stays the same, the file SHALL keep the exact version of its source, for example Guitar Pro 5.00; otherwise the newest version the crate can write SHALL be used, unless the client requests another one.

#### Scenario: Convert to another format
- **WHEN** a song opened from `song.gp` is saved as `song.gp5`
- **THEN** a Guitar Pro 5 file is written
- **AND** `song.gp` is unchanged and stays the source of the song

#### Scenario: Version is kept
- **WHEN** a Guitar Pro 5.00 file is opened, edited and saved to the same path
- **THEN** the file is still a Guitar Pro 5.00 file

#### Scenario: Extension is unknown
- **WHEN** the path ends in `.pdf` or has no extension
- **THEN** the tool returns an error that lists the extensions it can write

#### Scenario: New song without a path
- **WHEN** a song made with `create_song` is saved without a path
- **THEN** the tool returns an error that asks for one

#### Scenario: First save of a new song
- **WHEN** a song made with `create_song` is saved to `new.gp`
- **THEN** `new.gp` becomes its source, and later saves without a path use it

### Requirement: Existing files are protected
Every tool that writes a file of its own (`save_song`, `export_midi`, `extract_attachment`, `write_layout`) SHALL refuse to replace an existing file unless the client sets `overwrite`. `save_song` SHALL also refuse to replace the source file if another program changed it since it was opened.

#### Scenario: File exists
- **WHEN** a tool is asked to write to an existing path without `overwrite`
- **THEN** it returns an error that names the file and the parameter
- **AND** the file is unchanged

#### Scenario: Source changed by another program
- **WHEN** a song is open, another program changes its file, and `save_song` is called with `overwrite` for that file
- **THEN** the tool returns an error that suggests saving under another name
- **AND** the file keeps the changes of the other program

### Requirement: Verified writing
`save_song` SHALL read the encoded song back and compare it with the song in memory before it touches the target. It SHALL refuse to write a file that it cannot read back. It SHALL replace the target in one step, so that an error never leaves a damaged or partial file. For MusicXML it SHALL only warn if reading back fails, because the crate cannot read every valid MusicXML file it writes.

#### Scenario: Target format cannot hold a note
- **WHEN** a song with a quarter-note trill is saved as Guitar Pro 4, which cannot store it
- **THEN** the tool returns an error that names the track and the measure
- **AND** no file is created, and an existing target is unchanged

#### Scenario: Encoded file is unreadable
- **WHEN** the crate encodes a song without an error but cannot read the result back
- **THEN** the tool returns an error and writes nothing

#### Scenario: Writing fails
- **WHEN** the target cannot be replaced, for example because the disk is full
- **THEN** the old file is complete and unchanged, and no temporary file remains

### Requirement: Report of lost content
`save_song` SHALL report everything in the song that the written file does not contain, with its number and, where possible, its track and measure. This SHALL include losses that the crate does not report itself. If the save would replace an existing file and lose content, it SHALL be refused unless the client sets `accept_losses`.

#### Scenario: Conversion with losses
- **WHEN** a Guitar Pro 5 song with mixer settings is saved as a new `.gp` file, which does not keep them
- **THEN** the file is written
- **AND** the result lists the lost mixer settings

#### Scenario: Overwriting with losses
- **WHEN** a `.gp` file with a backing track is opened and saved to the same path with `overwrite`, but without `accept_losses`
- **THEN** the tool returns an error that lists the backing track and the sync points
- **AND** the file is unchanged

#### Scenario: Nothing is lost
- **WHEN** a song is saved in a format that holds all of its content
- **THEN** the result says that nothing was lost

### Requirement: Content adapted to the target format
Formats store some content in different places. `save_song` SHALL move such content to where the target format expects it, instead of losing it. This SHALL apply to the string order, tempo changes, lyrics, grace notes and simile marks.

#### Scenario: Tempo changes
- **WHEN** a `.gp` song with three tempo changes is saved as Guitar Pro 5
- **THEN** the Guitar Pro 5 file has the same three tempo changes at the same measures

#### Scenario: String order
- **WHEN** a `.gp` song is saved as Guitar Pro 5, or the other way round
- **THEN** every note keeps its pitch, its string number and its fret

#### Scenario: Lyrics
- **WHEN** a Guitar Pro 5 song with lyrics is saved as `.gp`, or a `.gp` song with lyrics on one track as Guitar Pro 5
- **THEN** each syllable belongs to the same beat as before

#### Scenario: Grace notes
- **WHEN** a Guitar Pro 5 song with a grace note at fret 5 before a note at fret 7 is saved as `.gp`, or the other way round
- **THEN** the file has the same grace note before the same note, and the measure keeps its length

#### Scenario: Simile marks
- **WHEN** a `.gp` song with simile marks is saved as Guitar Pro 5, which has no such marks
- **THEN** the marked measures contain the notes they stand for

### Requirement: Settings of the source file are kept
When a `.gp` or `.mscz` song is saved in the format of its source, the file SHALL keep the embedded files that the crate does not write itself, such as style sheet, preferences and views. Embedded files that no longer fit the edited song SHALL be left out and reported as lost content. Every `.gp` file SHALL contain the `VERSION` entry that files from Guitar Pro have.

#### Scenario: Edit a file in place
- **WHEN** a note of a `.gp` file is changed and the song is saved to the same path
- **THEN** the style sheet, preferences and views in the file are identical to those in the old file

#### Scenario: Tracks were added
- **WHEN** a track is added to a `.gp` song and the song is saved
- **THEN** the style sheet and the preferences are kept
- **AND** the views, which depend on the list of tracks, are left out and reported

#### Scenario: Format whose settings cannot be read
- **WHEN** a `.gpx` song is saved as `.gpx`, for which the crate does not give access to the embedded files
- **THEN** the report of lost content names the display settings

### Requirement: Close songs
`close_song` SHALL remove a song from memory. If the song has unsaved changes, it SHALL refuse unless the client sets `discard`.

#### Scenario: Unsaved changes
- **WHEN** `close_song` is called without `discard` for a song with unsaved changes
- **THEN** the tool returns an error that refers to `save_song` and `discard`
- **AND** the song stays open

#### Scenario: Song without changes
- **WHEN** `close_song` is called for a song without unsaved changes
- **THEN** the song is closed and its id is no longer valid
