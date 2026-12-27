## ADDED Requirements

### Requirement: Communication over stdio
The server SHALL speak the Model Context Protocol over standard input and standard output. It SHALL write nothing except protocol messages to standard output, and SHALL write log messages to standard error.

#### Scenario: Client connects
- **WHEN** a client starts the program and sends `initialize`
- **THEN** the server answers with its name, its version and the `tools` capability

#### Scenario: Standard output stays clean
- **WHEN** a client calls every tool at least once, including calls with damaged files and Guitar Pro clipboard files
- **THEN** every line on standard output is a valid JSON-RPC message

#### Scenario: Client disconnects
- **WHEN** the client closes standard input
- **THEN** the server ends with exit code 0 within 5 seconds

### Requirement: Access limited to one workspace directory
The server SHALL read and write files only inside one workspace directory. It SHALL take this directory from the option `--workspace <DIR>`, otherwise from the environment variable `GUITAR_PRO_MCP_WORKSPACE`, otherwise it SHALL use the current directory. Tools SHALL accept paths relative to the workspace and absolute paths inside it, and SHALL return relative paths.

#### Scenario: Option and variable are both set
- **WHEN** the server starts with `--workspace a` while `GUITAR_PRO_MCP_WORKSPACE` is `b`
- **THEN** the workspace is `a`

#### Scenario: Workspace does not exist
- **WHEN** the server starts with a workspace that is missing or is not a directory
- **THEN** it ends with a non-zero exit code and names the path on standard error

#### Scenario: Path leads outside the workspace
- **WHEN** a tool receives `../other/song.gp5` or an absolute path outside the workspace
- **THEN** it returns an error saying that the path is outside the workspace
- **AND** the server does not open the file

#### Scenario: Symbolic link leads outside the workspace
- **WHEN** a tool receives the path of a symbolic link inside the workspace whose target is outside
- **THEN** it returns the same error as for a path outside the workspace

#### Scenario: New file in a missing folder
- **WHEN** a tool is asked to write `new/song.gp5` and the folder `new` does not exist
- **THEN** it returns an error that names the folder, and does not create it

### Requirement: Self-describing tools
Every tool SHALL have a title, a description and a description of each parameter. Tools that change neither a song nor a file SHALL be marked read-only. Tools that can replace a file or discard unsaved changes SHALL be marked destructive. Tools that change a song only in memory SHALL be marked neither read-only nor destructive.

#### Scenario: Hints match the behaviour
- **WHEN** a client requests the tool list
- **THEN** `list_songs`, `open_song`, `read_song`, `read_measures`, `find_positions`, `compare_songs` and the `analyze_` tools are marked read-only
- **AND** `save_song`, `close_song`, `export_midi`, `update_file_metadata`, `extract_attachment` and `write_layout` are marked destructive
- **AND** all other tools carry neither mark

#### Scenario: Tool list stays small
- **WHEN** a client requests the tool list
- **THEN** the response is at most 50,000 bytes long

### Requirement: Common numbering
All tools SHALL number tracks, measures, voices, beats and strings from 1. String 1 SHALL be the top line of the tablature, on a guitar the high E string, whatever order the file format uses.

#### Scenario: Same music in two formats
- **WHEN** a `.gp5` file and a `.gp` file contain a note on the high E string at fret 3
- **THEN** reading either file shows this note with string 1 and fret 3

#### Scenario: Tuning that does not descend
- **WHEN** a `.gp5` file and a `.gp` file contain a five-string banjo track, whose fifth string sounds higher than its first
- **THEN** the short drone string has number 5 in both

### Requirement: Errors the client can act on
A tool that cannot do what it was asked SHALL return a tool result marked as an error instead of a protocol error. The message SHALL name the file, song, track, measure or parameter concerned, and SHALL give the valid values or a next step.

#### Scenario: Track out of range
- **WHEN** `read_measures` is called with track 9 on a song with 4 tracks
- **THEN** the error says that track 9 does not exist and that tracks 1 to 4 are valid

#### Scenario: Unknown song id
- **WHEN** a tool is called with a song id that is not open
- **THEN** the error says so and refers to `list_songs` and `open_song`

#### Scenario: Parameter does not match the schema
- **WHEN** `write_measures` is called with the duration `"quarter"` instead of a number
- **THEN** the result is a tool error that names the place, for example `measures[0].beats[2].duration`

#### Scenario: Unknown parameter
- **WHEN** a note contains the attribute `palmMute`, which does not exist
- **THEN** the result is a tool error that names the attribute and lists the valid ones
- **AND** the song is unchanged

### Requirement: Protection against damaged and hostile files
The server SHALL treat every file as untrusted. It SHALL refuse files larger than 64 MB, and MuseScore files larger than 32 MB, before loading them. It SHALL refuse files whose content unpacks to more than 128 MB before parsing them. A file that cannot be parsed, or that makes the parser crash, SHALL lead to an error result and SHALL NOT affect other songs or later calls.

#### Scenario: Damaged file
- **WHEN** `open_song` is called with a truncated Guitar Pro file
- **THEN** it returns an error that names the file
- **AND** no song is opened

#### Scenario: Parser crashes
- **WHEN** a file makes the parser panic
- **THEN** the tool returns an error
- **AND** the server still answers the next call, and songs opened earlier are unchanged

#### Scenario: File too large
- **WHEN** a tool is called with a file larger than the limit
- **THEN** it returns an error that states the size and the limit, without loading the file

#### Scenario: Small file that unpacks to a huge one
- **WHEN** a packed file of a few kilobytes unpacks to more than 128 MB, whatever size its header claims
- **THEN** the tool returns an error, and the server never holds the unpacked content in memory

### Requirement: Limited result size
A tool result SHALL contain at most 24,000 bytes of text. A longer result SHALL be cut between two entries, SHALL say that it is incomplete and SHALL say how to request the rest. Only a single measure that is larger on its own SHALL be returned whole.

#### Scenario: Dense measures
- **WHEN** `read_measures` is called for 32 measures that together exceed the limit
- **THEN** the result contains the first measures that fit
- **AND** it names the measure to continue with
