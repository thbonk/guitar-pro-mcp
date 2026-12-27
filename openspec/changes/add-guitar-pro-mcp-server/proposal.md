## Why

AI assistants cannot work with Guitar Pro files: the formats are binary or packed, so a model cannot see the music inside. The Rust crate [`guitarpro`](https://github.com/slundi/guitarpro) reads, writes, edits and analyses these files, but only Rust programs can use it. An MCP server makes its features available to every MCP client.

## What Changes

- Add `guitar-pro-mcp`, an MCP server in Rust. It communicates over stdio and only accesses files in one workspace directory.
- Open or create songs in memory, edit them in any number of steps, and write to disk only on request.
- Support every format the crate reads and writes: GP3, GP4, GP5, GP6 (`.gpx`), GP7 and later (`.gp`), MuseScore 4 (`.mscz`), MusicXML and the crate's score JSON. Opening one format and saving another converts a file.
- Read a song's overview and its notes, including all effects.
- Edit song properties, tracks, measures, notes, chords, lyrics and simile marks, and merge tracks.
- Analyse harmony, structure and playability, suggest fingerings and other positions on the neck, and compare songs.
- Export MIDI, change metadata without rewriting the music, extract embedded files, and write layout hints.
- Check every file before it replaces another one, and report what the target format cannot hold. The crate drops some content without notice, for example tempo changes when it writes a `.gp` song as GP5.

## Non-goals

- Drawing scores or playing audio. The renderer is a separate, unpublished crate.
- Remote access over HTTP, or several users at once.
- Functions the crate does not have, such as transposing a track or reading compressed MusicXML (`.mxl`).
- Parts of the crate that cannot be used yet: MNX (data types without a reader or writer) and Guitar Pro clipboard files (the crate cannot read back what it writes).

## Capabilities

### New Capabilities

- `mcp-server`: Transport, workspace restriction, error reporting, limits and protection against damaged files.
- `song-documents`: Listing, opening, creating, saving and closing songs, including conversion and loss reports.
- `song-reading`: Song overview and notes measure by measure.
- `song-editing`: Changes to song properties, tracks, measures and notes.
- `chords-and-lyrics`: Chord symbols, chord diagrams and lyrics.
- `song-analysis`: Harmony, structure, playability, positions and comparison.
- `midi-export`: Standard MIDI files that follow repeats and jumps.
- `file-utilities`: Metadata changes in place, embedded files and layout files.

### Modified Capabilities

None. The project has no specs yet.

## Impact

- **Code:** The repository contains no source code so far. This change adds the server and its tests.
- **Dependencies:** `guitarpro` is pinned to a commit on GitHub, because the release on crates.io lacks the editing functions. New dependencies include `rmcp` (the official MCP SDK) and `tokio`.
- **Documentation:** The README gets installation, configuration and a tool overview. The implementation follows `docs/dev/development-guidelines.md`.
