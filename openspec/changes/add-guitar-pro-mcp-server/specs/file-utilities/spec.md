## ADDED Requirements

### Requirement: Change metadata in place
`update_file_metadata` SHALL change title, subtitle, artist, album, music, words, copyright, transcriber, instructions and notices directly in a Guitar Pro or MuseScore file, without decoding and rewriting the music. Everything else in the file SHALL stay as it is. The tool SHALL replace the file in one step, and SHALL return the old and the new values.

#### Scenario: Correct a title
- **WHEN** the title of a `.gp` file with a backing track is changed
- **THEN** the file has the new title
- **AND** its notes, its backing track and its sync points are unchanged

#### Scenario: Field is not supported
- **WHEN** a field is given that the format cannot store, for example instructions in a MuseScore file
- **THEN** the error names the field and lists the fields of this format
- **AND** the file is unchanged

#### Scenario: File is open
- **WHEN** the file is open as a song
- **THEN** the tool returns an error that refers to `update_song` and `close_song`

### Requirement: Extract embedded files
`extract_attachment` SHALL write a file that is embedded in a song to the workspace: the backing track of a `.gp` file, or the thumbnail, style, settings and other files of a MuseScore file. The client SHALL choose the target path. The server SHALL NOT use names from inside the song file as a path.

#### Scenario: Backing track
- **WHEN** the backing track of a `.gp` song is extracted to `audio/backing.mp3`
- **THEN** this file contains exactly the embedded audio data

#### Scenario: Attachment does not exist
- **WHEN** the song has no attachment with the requested name
- **THEN** the error lists the attachments of the song

#### Scenario: Malicious entry name
- **WHEN** a MuseScore file contains an entry named `../../evil.sh` and it is extracted to `out.bin`
- **THEN** only `out.bin` in the workspace is written

### Requirement: Write layout files
`write_layout` SHALL write layout hints for a song to a `.msorlayout` file next to the song file: line breaks, page breaks, staff spacing, hidden staves, zoom and track height. Because the layout file belongs to one exact version of the song file, the tool SHALL refuse while the song has unsaved changes.

#### Scenario: Write line breaks
- **WHEN** `write_layout` is called for the saved song `song.gp` with line breaks after measures 4 and 8
- **THEN** `song.msorlayout` is written
- **AND** `read_song` shows both breaks and says that the layout file matches the song file

#### Scenario: Unsaved changes
- **WHEN** the song has unsaved changes or was never saved
- **THEN** the tool returns an error that refers to `save_song`

#### Scenario: Song file changed later
- **WHEN** the song is edited and saved after the layout file was written
- **THEN** `read_song` says that the layout file no longer matches the song file
