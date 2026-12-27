# guitar-pro-mcp

`guitar-pro-mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) (MCP) server for Guitar Pro files. An assistant that is connected to it can read, create, edit, analyse and convert tablature. It is written in Rust and uses the [`guitarpro`](https://github.com/slundi/guitarpro) crate.

Examples of what you can ask for:

- "Which chords and which key does the rhythm guitar in `song.gp5` use?"
- "Make a copy of `song.gp` in drop D and write a bass track for the verse."
- "Which measures of the solo are the hardest, and where else on the neck can I play them?"
- "Convert all `.gp3` files in this folder to `.gp` and tell me what gets lost."

## Installation

### Download

The [releases](https://github.com/thbonk/guitar-pro-mcp/releases) contain programs for macOS (Apple Silicon) and Windows (64-bit). Unpack the archive and put the program into a folder of your choice.

The programs are not signed, so the system may block the first start. On macOS, remove the block with:

```sh
xattr -d com.apple.quarantine guitar-pro-mcp
```

On Windows, choose "More info" and then "Run anyway".

### Build it yourself

You need Rust 1.89 or later and Git.

```sh
git clone https://github.com/thbonk/guitar-pro-mcp.git
cd guitar-pro-mcp
cargo install --path .
```

This puts the program `guitar-pro-mcp` into `~/.cargo/bin`.

## Workspace

The server only reads and writes files in one folder, the workspace. Paths that lead outside are refused, also through symbolic links. The workspace is, in this order:

1. the folder given with `--workspace <DIR>`
2. the folder in the environment variable `GUITAR_PRO_MCP_WORKSPACE`
3. the folder in which the server is started

Many clients start servers in a folder of their own, so set the workspace explicitly.

## Client configuration

The server communicates over standard input and output; the client starts it. For Claude Code:

```sh
claude mcp add guitar-pro -- guitar-pro-mcp --workspace ~/Music/Tabs
```

Claude Desktop and many other clients use a JSON file. They usually need complete paths:

```json
{
  "mcpServers": {
    "guitar-pro": {
      "command": "/Users/me/.cargo/bin/guitar-pro-mcp",
      "args": ["--workspace", "/Users/me/Music/Tabs"]
    }
  }
}
```

## How it works

`open_song` and `create_song` return a song id that the other tools need. Edits change the song in memory. Only `save_song` writes the song file, so **unsaved changes are lost when the client ends the server**.

Files are safe from accidents:

- Existing files are only replaced if `overwrite` is set.
- After encoding, `save_song` reads the result back and compares it with the song. It lists everything that the file does not contain.
- An existing file is not replaced if that would lose content, unless `accept_losses` is set.
- If another program has changed the file since it was opened, it is not replaced.

Tracks, measures, voices, beats and strings are numbered from 1. String 1 is the top line of the tablature.

## Tools

| Tool | Purpose |
| --- | --- |
| `list_songs` | List song files in the workspace and open songs |
| `open_song`, `create_song`, `close_song` | Open, create and close songs |
| `save_song` | Save a song or convert it to another format |
| `read_song` | Show metadata, tracks and structure; on request mixer, notation, lyrics, chord diagrams, page setup, embedded files, sync points and layout |
| `read_measures` | Read the notes of a track |
| `write_measures` | Write the notes of a track |
| `update_song` | Change metadata, initial tempo and page setup |
| `add_track`, `update_track`, `remove_tracks`, `reorder_tracks`, `merge_tracks` | Edit tracks, including tuning, instrument and mixer |
| `insert_measures`, `remove_measures`, `update_measures` | Edit measures: time signature, key, tempo, repeats, endings, markers and directions |
| `apply_simile_marks` | Replace repeated measures by simile marks, or the other way round |
| `add_fingering` | Write suggested fingers into the notes |
| `set_chords`, `set_lyrics`, `copy_lyrics` | Edit chords and lyrics |
| `analyze_harmony` | Find chords, keys and scales |
| `analyze_structure` | Find sections, repeats and the order in which the measures play |
| `analyze_playability` | Rate the difficulty and suggest a fingering |
| `find_positions` | Find other places on the neck for a beat or a passage |
| `compare_songs` | Compare the notation of two songs |
| `export_midi` | Write a MIDI file |
| `update_file_metadata` | Change title, artist and other texts in a file without touching the rest |
| `extract_attachment` | Save an embedded file, such as the backing track |
| `write_layout` | Write display hints to a `.msorlayout` file, which Guitar Pro does not read |

## Formats

| Format | Extensions |
| --- | --- |
| Guitar Pro 3, 4, 5 | `.gp3`, `.gp4`, `.gp5` |
| Guitar Pro 6 | `.gpx` |
| Guitar Pro 7 and later | `.gp` |
| MuseScore | `.mscz` |
| MusicXML, not compressed | `.musicxml`, `.xml` |
| Score JSON of the `guitarpro` crate | `.score`, `.msor` |

All formats can be read and written. Not supported are Guitar Pro 1 and 2, compressed MusicXML (`.mxl`) and the clipboard files of Guitar Pro.

### What gets lost

`save_song` reports the losses of the song at hand. Typical ones are:

| Saved as | Often lost |
| --- | --- |
| `.gp3` | Second voice, most playing techniques and types of slides and harmonics, fingering, key changes, directions such as "D.S." |
| `.gp4` | Second voice, accents, octave signs, directions |
| `.gp5` | Slurs, ornaments, arpeggios, hairpins, fermatas, voices 3 and 4 |
| `.gpx`, `.gp` | Volume and pan of the tracks, most changes of the mixer within a song, page setup |
| `.mscz`, `.musicxml` | Many playing techniques, chord diagrams, colours |
| Any format | The backing track with its sync points: a `.gp` file that is saved loses it |

To correct only the texts of a `.gp` file with a backing track, use `update_file_metadata`, which keeps the audio.

Style sheet and views of `.gp` and `.mscz` files are kept when the song is saved in the same format. Those of `.gpx` files are always lost.

## Limits

| What | Limit |
| --- | --- |
| Size of a file | 64 MB, MuseScore 32 MB |
| Unpacked size of a file | 128 MB |
| Open songs | 16 |
| Measures of a new song | 2,000 |
| Measures per call | 32 for reading, 64 for writing |
| Strings per track in Guitar Pro 3 to 5 | 7 |
| Measures played in a MIDI file, with repeats | 10,000 |

- MuseScore files do not contain the usual volume of 104. Read again, such tracks have the volume 95. This is not reported.
- A damaged `.gpx` file can request up to 2 GB of memory. If the system refuses, the server ends.

## Development

The rules are in the [development guidelines](docs/dev/development-guidelines.md). An additional test opens, edits and converts real files. It runs if an environment variable names a folder with songs:

```sh
GUITAR_PRO_MCP_CORPUS=/path/to/songs cargo test --release --test tools corpus
```

The `test` folder of the [`guitarpro` repository](https://github.com/slundi/guitarpro) is a good choice.

### Releases

Every update of a pull request and every merge into `main` is checked and built for macOS and Windows.

To publish a release, open **Actions → Release → Run workflow** on GitHub and enter the version number, such as `0.1.0`. The workflow then

1. creates the branch `rel-0.1.0` from `main` and sets the version number in its `Cargo.toml` and `Cargo.lock`,
2. tests and builds the programs for macOS (Apple Silicon) and Windows from this branch,
3. publishes the release with the tag `v0.1.0`.

`main` stays as it is. If a build fails, nothing is published, but the branch remains. Re-run the failed jobs, or delete the branch before you start the release again.

### Runner for macOS

The macOS jobs run on GitHub's machines. To use a self-hosted runner instead, set the repository variable `MACOS_RUNNER` to its label. Without the variable, GitHub's machines are used again. Pull requests from forks use GitHub's machines.

A fork can change the workflow and request the self-hosted runner. Therefore, the repository must require approval for all external contributors (**Settings → Actions → General**). Check all changes of a fork before approving its run.

## Licence

[Apache License 2.0](LICENSE)
