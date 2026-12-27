## 1. Project setup

- [x] 1.1 Create the package `guitar-pro-mcp` (edition 2024, `rust-version = "1.89"`, licence Apache-2.0) with `main.rs`, `lib.rs`, lints, `clippy.toml` and `.gitignore` as in the development guidelines; formatting, Clippy and tests pass
- [x] 1.2 Add the dependencies from design decisions 1 and 13, with `zip` limited to `deflate`; `cargo tree -i zstd-sys` finds nothing, and `Cargo.lock` is part of the repository
- [x] 1.3 Create the modules `mcp`, `domain` and `storage`, each with its own `thiserror` type
- [x] 1.4 Parse `--workspace`, `--help`, `--version` and `GUITAR_PRO_MCP_WORKSPACE`, writing help to stderr; test which source wins
- [x] 1.5 Start an `rmcp` server without tools over stdio, with `tracing` on stderr; a process test checks the answer to `initialize` and exit code 0 after stdin is closed
- [x] 1.6 End with a non-zero exit code if the workspace is missing or not a directory; test both cases

## 2. Workspace and files

- [x] 2.1 Resolve paths of existing files in the workspace; test relative and absolute paths, `..`, and symbolic links to places outside
- [x] 2.2 Resolve paths of new files through their parent folder; test a missing folder and a parent folder that is a link to a place outside
- [x] 2.3 Read files with the limits of 64 MB, and 32 MB for MuseScore; test with a sparse file that a file above the limit is refused before loading
- [x] 2.4 Write files in one step with `tempfile` (`persist_noclobber` or `persist`) and set normal permissions; test a new, an existing and a replaced target
- [x] 2.5 Test that a failed write leaves the old file complete and no temporary file behind
- [x] 2.6 List song files recursively, without hidden folders, links to places outside and `.xml` files that are not MusicXML; test sorting, filters and the limit of 200

## 3. Test songs

- [x] 3.1 Build a song in test code with guitar, bass and drums, 8 measures, and changes of time signature and key
- [x] 3.2 Build a song that uses every beat attribute of the `song-reading` spec once
- [x] 3.3 Build a song that uses every note attribute of the `song-reading` spec once
- [x] 3.4 Build songs with tempo changes, repeats with endings, simile marks, lyrics, and chords with diagrams

## 4. Formats

- [x] 4.1 Define the file formats with their exact versions, extensions and the list for error messages; test the mapping from extensions
- [x] 4.2 Detect the format from the bytes; test wrong extensions, clipboard data, `.mxl`, Guitar Pro 2 and unknown content
- [x] 4.3 Check the unpacked size: ZIP entries with a counter that stops at 128 MB, `.gpx` by the length in its header; test with a small archive that unpacks to more
- [x] 4.4 Run crate calls in `spawn_blocking` and turn a panic into an error; test with a truncated file and a `.gpx` file that makes the reader panic
- [x] 4.5 Convert between bytes and `Song` for Guitar Pro 3, 4 and 5 with all exact versions; test round trips
- [x] 4.6 Convert between bytes and `Song` for `.gpx` and `.gp`, and separate the backing track; test round trips
- [x] 4.7 Keep the other archive entries of `.gp` files and add them when writing, at least `VERSION`; test that they are identical afterwards
- [x] 4.8 Read MuseScore files and keep the archive and the `LossReport`; test with an archive built in code
- [x] 4.9 Write MuseScore files with container, score and the kept entries except the thumbnail; test a round trip
- [x] 4.10 Read partwise and timewise MusicXML without document type declaration, and keep the `LossReport`; test both kinds
- [x] 4.11 Write MusicXML with `song_to_score_partwise`, adding the changes of time and key signature that it drops; test that the notes can be read back
- [x] 4.12 Read and write score JSON (`.score`, `.msor`); test a round trip and an unknown format version

## 5. Normal form and open songs

- [x] 5.1 Reverse the strings of a track, including notes and chord diagrams, which are cut to the number of strings first; test that pitches stay the same and that reversing twice changes nothing
- [x] 5.2 Decide when to reverse, by format or by neighbouring strings; test guitar, ukulele, five-string banjo and drums
- [x] 5.3 Move tempo changes at the start of a measure to `MeasureHeader.tempo`; test with Guitar Pro 5 and `.gp`
- [x] 5.4 Move lyrics to tracks and beats with `to_track_lyrics`; test with Guitar Pro 5
- [x] 5.5 Write the function that restores numbering, start positions, indices and MIDI channels after a structural change; test it on a song with wrong values
- [x] 5.6 Define the open song with id, source, hash, embedded files and marker for unsaved changes
- [x] 5.7 Keep up to 16 open songs with one lock each; test the limit, an unknown id, and that opening a file twice gives the same id

## 6. Tool foundation and song tools

- [x] 6.1 Add the wrapper `Strict<T>` for parameters; test the messages for a wrong type, an unknown attribute and a missing parameter
- [x] 6.2 Convert errors to tool results with a next step, and one-based numbers to newtypes; test the messages for track and measure out of range
- [x] 6.3 Write results as compact JSON and cut lists before 24,000 bytes with the start of the next part; test the limit
- [x] 6.4 Add `list_songs`; test files, open songs, unsaved changes and filters
- [x] 6.5 Add `open_song` with overview and import report; test every format, damaged files and files that are already open
- [x] 6.6 Add `create_song` with default content; test the defaults and all parameters
- [x] 6.7 Add `close_song` with `discard`; test with and without unsaved changes
- [x] 6.8 Write the server instructions: open or create, edit, save; numbers start at 1, string 1 is the top line

## 7. Reading

- [x] 7.1 Define the parameter and result types for beats with descriptions of all attributes
- [x] 7.2 Define the parameter and result types for notes with descriptions of all attributes
- [x] 7.3 Convert beats from the crate to the beat form; test every beat attribute with the song from 3.2
- [x] 7.4 Convert notes from the crate to the beat form; test every note attribute with the song from 3.3
- [x] 7.5 Add `read_measures` with range, rests, simile marks and continuation; test the end of the song and dense measures
- [x] 7.6 Add pitches on request and names of percussion keys; test a capo and a drum track
- [x] 7.7 Add `read_song` with metadata, tracks and the list of measures at which something changes; test with the songs from 3.1 and 3.4
- [x] 7.8 Add the sections for mixer, notation settings, lyrics, chord diagrams and page setup; test that the overview names the sections with content
- [x] 7.9 Add the sections for embedded files and sync points; test with a `.gp` file built in code

## 8. Saving

- [x] 8.1 Adapt the string order to the target format; test `.gp` to Guitar Pro 5 and back with a guitar and a banjo track
- [x] 8.2 Adapt tempo changes to the target format; test three tempo changes from `.gp` to Guitar Pro 4 and 5 and back
- [x] 8.3 Adapt lyrics with `song_lyrics_from_track`, and report lyrics of further tracks that Guitar Pro 3 to 5 cannot hold; test the syllables
- [x] 8.13 Convert between grace notes on a note (Guitar Pro 3 to 5) and beats of grace notes (`.gp`, `.gpx`); test both directions and grace notes without a following note on their string
- [x] 8.4 Replace simile marks by the notes they stand for; test marks for one and for two measures
- [x] 8.5 Compare metadata, measure headers and track settings of two songs, ignoring default values, internal ids and trailing line breaks
- [x] 8.6 Compare beats and notes of two songs and name track and measure of each difference
- [x] 8.7 Combine the comparison with the crate's `LossReport`s and with embedded files that are not written; test mixer settings and backing track
- [x] 8.8 Encode, read back and compare before writing; refuse unreadable output, but only warn for MusicXML
- [x] 8.9 Find the track and the measure that cannot be encoded; test with a quarter-note trill in Guitar Pro 4
- [x] 8.10 Add `save_song` with path, format and exact version; test source, new path, first save, unknown extension and kept version
- [x] 8.11 Add `overwrite`, `accept_losses` and the check for a source changed by another program; test each refusal and that the target stays unchanged
- [x] 8.12 Leave out `PartConfiguration` and `LayoutConfiguration` if the track list changed; test an edited and an extended `.gp` file

## 9. Song and tracks

- [x] 9.1 Apply edits to a copy, restore the invariants and swap it in; test an edit that fails halfway and 20 simultaneous edits
- [x] 9.2 Add `update_song` for metadata, tempo and page setup; test unchanged properties, cleared texts and the tempo range
- [x] 9.3 Add names for instruments (`CHANNEL_DEFAULT_NAMES`), common tunings and pitches; test unknown names
- [x] 9.4 Add `add_track` with a free MIDI channel; test a bass, a drum track and the case that no channel is free
- [x] 9.5 Add `update_track` for names, instrument, colour, mixer, mute, solo, visibility and notation settings
- [x] 9.6 Add tuning, capo and number of frets to `update_track`; test the note about changed pitches and notes on missing strings
- [x] 9.7 Add `remove_tracks` with the report on tempo changes and lyrics; test removing all tracks
- [x] 9.8 Add `reorder_tracks`; test an incomplete order
- [x] 9.9 Add `merge_tracks` with choices per measure; test the kept originals, dropped notes, and drums with guitar
- [x] 9.10 Add the preview to `merge_tracks`; test that the song stays unchanged

## 10. Measures and notes

- [x] 10.1 Add `insert_measures` for empty measures; test inside a 3/4 song and at the end
- [x] 10.2 Add copies of existing measures to `insert_measures`; test all tracks
- [x] 10.3 Add `remove_measures`; test a removed tempo change, an incomplete repeat and removing all measures
- [x] 10.4 Add `update_measures` for time signature, key, tempo, triplet feel, double bar and free time; test beats that no longer fit
- [x] 10.5 Add repeats, alternate endings, markers and directions to `update_measures`; test that 2 plays in total are stored as 1 additional play
- [x] 10.6 Convert beats from the beat form to the crate; test every beat attribute
- [x] 10.7 Convert notes from the beat form to the crate; test every note attribute
- [x] 10.8 Check that the beats fill the measure, including dots and tuplets; test the message for missing and surplus time
- [x] 10.9 Check strings, frets, percussion keys and ties; test that the message names measure, voice and beat
- [x] 10.10 Add `write_measures`; test an invalid third measure, `allow_incomplete`, an empty voice and unlisted voices
- [x] 10.11 Keep the existing `Beat` if the beat form is equal; test that writing back all measures of all test songs changes nothing
- [x] 10.12 Add `apply_simile_marks` for marking and expanding; test measures 2 to 4 that equal measure 1
- [x] 10.13 Add `add_fingering` with `replace`; test kept fingerings and a drum track

## 11. Chords and lyrics

- [x] 11.1 Find a beat by measure, voice and number and convert it to `BeatAt`; test a beat that does not exist
- [x] 11.2 Add `set_chords` for names, removal and clearing the track; test an unknown chord type and a drum track
- [x] 11.3 Add diagrams to `set_chords` and remove unused ones with `prune_diagrams`; test a wrong number of strings
- [x] 11.4 Test that chord diagrams survive saving as Guitar Pro 5 and as `.gp`
- [x] 11.5 Add `set_lyrics` for up to 5 lines; test rests, surplus syllables and removing one line
- [x] 11.6 Add `copy_lyrics` with the number of copied, joined and dropped syllables; test eighth notes to quarter notes

## 12. Analysis

- [x] 12.1 Derive the `Score` from an open song with the correct string order; test that the analysis sees unsaved changes and leaves the song unchanged
- [x] 12.2 Add `analyze_harmony` with chord names; test Am, F, C, G and a drum track
- [x] 12.3 Add keys and key changes to `analyze_harmony`, with major and minor first among equals; test that C major and A minor lead
- [x] 12.4 Add `analyze_structure` with labelled sections; test the form A, B, A, B
- [x] 12.5 Add repeats, play order as ranges and runs of simile marks to `analyze_structure`; test two endings and D.S. al Coda
- [x] 12.6 Add `analyze_playability` with score, hardest measures and reasons; test a stretch from fret 1 to 12
- [x] 12.7 Add the suggested fingering for a range to `analyze_playability`
- [x] 12.8 Add `find_positions` for one beat; test that string numbers are converted correctly and that the same notes keep their pitches
- [x] 12.9 Add ranges of measures to `find_positions`; test the limit of 256 beats
- [x] 12.10 Add `compare_songs` that pairs the tracks of two songs; test a different track order and different formats
- [x] 12.11 Add differing and transposed measures to `compare_songs`; test one changed note and a measure two semitones higher

## 13. MIDI and file utilities

- [x] 13.1 Add `export_midi`; test the length with a repeat, a tempo change and the limit of 10,000 measures
- [x] 13.2 Add tracks, lyrics, transposition, volume and pan to `export_midi`; test that drums are not transposed
- [x] 13.3 Add `update_file_metadata`; test that only the metadata of a `.gp` file changes
- [x] 13.4 Refuse unsupported fields and files that are open in `update_file_metadata`; test both
- [x] 13.5 Add `extract_attachment`; test the backing track, an unknown name and an entry named `../../evil.sh`
- [x] 13.6 Add `write_layout`; test line breaks and the refusal with unsaved changes
- [x] 13.7 Add the layout section to `read_song`; test a matching and an outdated layout file

## 14. Checks of the complete server

- [x] 14.1 Test the tool list: 31 tools, title, descriptions of all parameters, hints as in the `mcp-server` spec, at most 50,000 bytes
- [x] 14.2 Extend the process test to call every tool, a damaged file and clipboard data; every line on stdout is a JSON-RPC message
- [x] 14.3 Test a song with guitar, bass and drums from `create_song` to `write_measures` and `save_song` in all five Guitar Pro formats
- [x] 14.4 Test inserted and removed measures and added, removed, merged and reordered tracks, followed by saving as `.gp5` and `.gp`
- [x] 14.5 Test 1,000 randomly damaged versions of the test songs; the server answers every call and still works afterwards
- [x] 14.6 Add the corpus test for `GUITAR_PRO_MCP_CORPUS` that opens every file and writes its measures back unchanged
- [x] 14.7 Extend the corpus test to save every file in every format and check that each difference is in the report
- [x] 14.8 Run the corpus test with the `test` folder of the crate's repository, and add a task here for each problem found
- [x] 14.9 Problem found: writing a beat back dropped a chord without a name, with its diagram
- [x] 14.10 Problem found: the report did not mention lyrics that are lost because no note follows for them
- [x] 14.11 Problem found: `read_song` showed one empty notice for Guitar Pro 5 files without notices
- [x] 14.12 Problem found: the tool list exceeded 50,000 bytes; remove number formats such as `uint8` from the schemas


## 15. Documentation and release check

- [x] 15.1 Describe installation, workspace and client configuration in the README
- [x] 15.2 Describe the tools, formats, limits and known losses in the README
- [x] 15.3 Use the server from an MCP client: open a file, change notes, save it, convert it and export MIDI
- [ ] 15.4 Open saved files in Guitar Pro 7 or 8: a new song, a `.gp` file edited in place and a file converted from Guitar Pro 5; record the result in the open questions of the design
- [x] 15.5 Go through the review checklist of the development guidelines and check that every scenario of the specs has a test
