## Context

The repository contains a README, a licence and `docs/dev/development-guidelines.md`, but no code. The proposal explains why the server is needed; the specs define what it does. This document explains how to build it.

The crate `guitarpro` does the musical work. These facts about it shape the design. They come from test programs run against commit `3cfe6c2` and the 252 test files in its repository:

- **Release:** Version 0.6.3 on crates.io lacks the modules `edit`, `io::any`, `analysis::bars` and `analysis::positions` and the layout file functions. The commit has them, but reports the same version number.
- **Two models:** The legacy `Song` can be read, edited and written in all Guitar Pro formats. The optimized `Score` (inside `LoadedScore`) is the basis for most analyses, MIDI, MuseScore and score JSON. Converters exist in both directions.
- **String order:** `.gp` and `.gpx` files store the lowest line first, Guitar Pro 3 to 5 the top line first. The writers do not reorder, so a plain conversion turns the tablature upside down.
- **Silent losses:** Writing a `.gp` or `.gpx` song as Guitar Pro 4 or 5 drops all tempo changes and keeps only the initial tempo. Writing `.gp` drops the backing track, the sync points, and every archive entry except `Content/score.gpif`. `Song::write_losses` covers only Guitar Pro 3 to 5 and reports none of this.
- **Unreadable output:** In 1,260 conversions, 5 failed with an error, and 2 produced a file that the crate itself cannot read.
- **Robustness:** Damaged `.gpx` files can make the reader panic or reserve gigabytes of memory. Reading clipboard data prints to stdout.
- **Speed:** Reading takes at most 4 ms, every analysis at most 24 ms, cloning a `Song` at most 1.5 ms.

## Goals / Non-Goals

**Goals:**

- Make every usable feature of the crate reachable through a tool (see [Coverage of the crate](#12-coverage-of-the-crate)).
- Never damage a file, and never lose content without telling the client.
- Keep tool list and results small enough for a model's context.

**Non-Goals:**

- Undo. A client can close a song without saving and open it again.
- MCP resources and prompts. Tools cover all use cases, and not every client supports the others.
- Keeping the backing track of a `.gp` file when its music is edited. The crate cannot write it; `update_file_metadata` keeps it.
- Everything listed as a non-goal in the proposal.

## Decisions

### 1. Pin `guitarpro` to a commit

```toml
guitarpro = { git = "https://github.com/slundi/guitarpro", rev = "3cfe6c231a30bf2bc2209307be139dc3c57b2081", default-features = false }
```

"All features of the crate" is only possible with the unreleased modules. The default features only add ZIP codecs that neither Guitar Pro nor MuseScore uses, one of them (`zstd`) in C. The server's own dependency on `zip` must leave them out too, because Cargo merges the features of both.

*Alternatives:* The crates.io release lacks a third of the features. A copy in this repository would have to be maintained. Switch to crates.io as soon as a release contains `edit`. Until then the server cannot be published on crates.io itself, because that does not allow git dependencies.

### 2. One package, three layers

The layers and their rules are those of the development guidelines. Dependencies point downwards only.

```text
src/
  main.rs        options, logging to stderr, stdio transport
  lib.rs
    mcp/           tools, parameter and result types, error texts,

                 conversion of one-based to zero-based numbers
    domain/        open songs, normal form, adaptation, verification,
                 beat form (music/), edits (edit/), analyses (analysis/),
                 MIDI, layout files
  storage/       workspace paths, listing, limits, format detection,
                 bytes to raw song and back, archives, atomic writing
```

Storage offers two kinds of functions: some work on paths, some only on bytes. The domain uses only those on bytes, so it stays independent of the file system. Newtypes such as `TrackIndex`, `MeasureIndex` and `StringNumber` keep the numbers apart.

The beat form belongs to the domain, because the comparison after saving uses it too.

Options are parsed by hand, because there are only `--workspace`, `--help` and `--version`.

### 3. Songs stay open in memory

`open_song` and `create_song` return a short song id; all other tools take it. An open song consists of the `Song`, its source (path, format, exact version, hash of the bytes), the embedded files, and a marker for unsaved changes.

*Alternative:* Stateless tools that take a path and write immediately. Every small edit would then rewrite the file, with a new chance of losses, and a half-finished arrangement would already have replaced the original.

### 4. The legacy `Song` in one normal form

The legacy `Song` is the working model, because the crate's editing functions and Guitar Pro writers need it. `Score` is derived from it for each analysis or export. That costs a few milliseconds, and there is no second copy that could become outdated.

After loading, every song is brought into the same form, so that edits and tools never have to ask where it came from:

| Content | Normal form |
| --- | --- |
| Strings | `strings[0]`, `Note.string` 1 and the first entry of chord diagrams are the top line of the tablature |
| Tempo change at the start of a measure | `MeasureHeader.tempo`; 0 means no change |
| Tempo change within a measure | `mix_table_change` of the beat |
| Lyrics | On the track and its beats (`to_track_lyrics`) |
| Grace notes | As in the source: on the note (Guitar Pro 3 to 5), or as a beat of their own (`.gp`, `.gpx`), marked by the grace duration 0 |
| Backing track | Moved out of the `Song` to the embedded files, so that edits do not copy the audio |

The string order follows from the format for all Guitar Pro files. For MuseScore, MusicXML and score JSON it is detected: if most neighbouring strings ascend in pitch, the order is reversed. Comparing only the first and last string would fail for a five-string banjo. Percussion tracks are never reversed. The analyses of the crate expect strings that descend in pitch, so `analysis::score` sorts the tuning of a banjo for them. Guitar Pro 3 to 5 pad chord diagrams to seven strings, so a diagram is cut to the number of strings before it is reversed.

### 5. Loading

1. Resolve the path in the workspace and check the file size.
2. Detect the format from the bytes: `detect_format` for Guitar Pro and MuseScore, the root element for MusicXML, a leading `{` for score JSON. Refuse clipboard files here, before the crate can print to stdout.
3. Check the unpacked size. For ZIP archives, unpack every entry into a counter that stops at 128 MB, because the size in the header may be wrong. For `.gpx`, check the length in the header; the crate never unpacks more than that.
4. Parse in `spawn_blocking`. A panic becomes a `JoinError`, and this becomes a tool error.
5. Bring the song into normal form and register it.

MusicXML is parsed with `quick-xml` into the crate's types, after removing the document type declaration. For writing, the changes of time and key signature are added to the result of `song_to_score_partwise`, which drops them. The crate's other conversion keeps them, but drops strings and frets.

### 6. Saving

```text
song ─ adapt ─ encode ─ add archive entries ─ decode ─ compare ─ policy ─ replace file
```

1. **Adapt** a copy to the target format: string order, tempo changes into the mix table (Guitar Pro 3 to 5), lyrics to the song (`song_lyrics_from_track`), grace notes to the note or to a beat of their own, simile marks expanded.
2. **Encode** with the crate. Use the exact version of the source if the format is the same. Version 5.20 is not offered, because the crate writes such files as 5.10. Tracks with more than 7 strings are refused for Guitar Pro 3 to 5, because the file would be malformed.
3. **Add archive entries.** `.gp` files get the entries of the source, or at least `VERSION` with `7.0`, which all 76 examined files contain. `PartConfiguration` and `LayoutConfiguration` depend on the track list and are left out if it changed. MuseScore files keep all entries except the score and the thumbnail.
4. **Decode** the bytes with the loading code and bring them into normal form.
5. **Compare** with the song in memory. Together with the crate's `LossReport`s this gives the list of lost content. The comparison ignores default values, internal ids and trailing line breaks. Words of the lyrics for which there is no note are compared separately, because no beat has them.
6. **Apply the policy:** unreadable output is refused; losses are refused if a file would be replaced, unless `accept_losses` is set.
7. **Replace the file** with a `tempfile::NamedTempFile` in the target folder: `persist_noclobber` without `overwrite`, otherwise `persist`. The temporary file gets the permissions of the old file or the usual default, because `tempfile` creates files that only the owner can read.

If encoding or decoding fails, the tool encodes each measure of each track on its own to find the one responsible. In tests this named the right measure in 6 of 6 cases.

Before replacing the source, its hash is compared with the one from opening. After saving to the source, the song has no unsaved changes. A save to another path clears the marker only if nothing was lost, and does not change the source.

*Alternative:* Trust the crate's result and `write_losses`. The measurements above show that this would lose content without notice.

### 7. Edits work on a copy

An edit clones the `Song`, changes the clone, renumbers it, and swaps it in only if everything succeeded. This makes every edit atomic, even if the crate panics halfway. A single function restores the invariants after each structural change: measure numbers and start positions (first start 960, 960 ticks per quarter), `track_index`, `header_index`, `measure_index`, beat starts, track numbers and 64 MIDI channels.

Each song has its own `std::sync::Mutex`, locked only inside `spawn_blocking` and never across an `.await`. A poisoned lock can be used again, because the song is only replaced as a whole.

### 8. One compact form for music

`read_measures` and `write_measures` share one set of types. Example of a beat:

```json
{"duration": 8, "chord": "Am", "notes": [{"string": 2, "fret": 1}, {"string": 5, "fret": 0, "let_ring": true}]}
```

- Defaults are left out. A measure with notes then takes 234 bytes in the median and 631 bytes in the 90th percentile.
- `string` and `fret`, or `percussion` with the General MIDI key.
- Repeats are entered as the total number of plays. The crate stores the number of additional plays.
- When writing, a beat that equals the existing beat at its position keeps the existing `Beat`. Attributes that the form does not show, such as display settings, survive this way.
- `pitch` is added on request when reading and ignored when writing.

### 9. 31 tools

| Group | Tools |
| --- | --- |
| Songs | `list_songs`, `open_song`, `create_song`, `save_song`, `close_song` |
| Reading | `read_song`, `read_measures` |
| Song and tracks | `update_song`, `add_track`, `update_track`, `remove_tracks`, `reorder_tracks`, `merge_tracks` |
| Measures | `insert_measures`, `remove_measures`, `update_measures`, `write_measures`, `apply_simile_marks`, `add_fingering` |
| Chords and lyrics | `set_chords`, `set_lyrics`, `copy_lyrics` |
| Analysis | `analyze_harmony`, `analyze_structure`, `analyze_playability`, `find_positions`, `compare_songs` |
| Files | `export_midi`, `update_file_metadata`, `extract_attachment`, `write_layout` |

*Alternative:* One tool to search for actions and one to execute them. That saves context with hundreds of actions, but costs an extra call each time and hides the parameter types. The largest schema, `write_measures`, has 10 KB. The complete list has 48,000 bytes and stays within the limit of 50,000. Number formats such as `uint8` are removed from the schemas, because they only take space. A test checks the limit.

Edits in memory are not marked destructive: nothing on disk changes, and a client that asks for confirmation on every note would be unusable. The step that matters, `save_song`, is marked.

### 10. Results are compact JSON text

Results are one text block with compact JSON. There are no output schemas and no `structured_content`: they would repeat the beat form in the tool list and send every result twice. Lists are cut at whole entries before the result exceeds 24,000 bytes, and then contain the start of the next part.

### 11. Errors

Each layer has its own `thiserror` type. The MCP layer turns them into `CallToolResult::error` with a next step.

Parameters use `Parameters<Strict<T>>`. `Strict` is a small wrapper that deserializes with `serde_path_to_error` and passes on the schema of `T`. All parameter types use `deny_unknown_fields`. Without the wrapper, the message for a wrong duration would not say which of the beats is meant. `rmcp` already returns such errors as tool errors. A test program confirmed messages such as `measures[0].beats[0].duration: invalid type: string "quarter", expected u8`.

### 12. Coverage of the crate

| Feature of the crate | Used by |
| --- | --- |
| Readers and writers for GP3, GP4, GP5, GPX, GP, MSCZ, MusicXML, score JSON; `detect_format` | `open_song`, `save_song` |
| Converters between the models, `LossReport` | `open_song`, `save_song`, all analyses |
| `io::metadata_patch` | `update_file_metadata` |
| MuseScore archive entries, backing track | `read_song`, `extract_attachment` |
| Sync points | `read_song` |
| `edit::chords` | `set_chords`, `write_measures` |
| `edit::lyrics` | `set_lyrics`, `copy_lyrics`, `save_song` |
| `edit::merge_tracks`, `edit::tracks` | `merge_tracks`, `remove_tracks`, `reorder_tracks` |
| `analysis::chords`, `analysis::scales` | `analyze_harmony` |
| `analysis::section_form`, `form`, `repeats` | `analyze_structure`, `apply_simile_marks` |
| `analysis::effort`, `fingering` | `analyze_playability`, `add_fingering` |
| `analysis::alternatives`, `positions` | `find_positions` |
| `analysis::notation`, `bars` | `compare_songs` |
| `audio::midi_export`, General MIDI names | `export_midi`, `add_track`, `update_track`, `read_song` |
| `LayoutFile` | `write_layout`, `read_song` |

Not used, because there is nothing to call: MNX (types without a reader or writer) and `PlaybackScore` (types only). Not used, because it is broken: clipboard files. Not part of the crate: the renderer, the command line tool, the desktop app and the web server in the same repository.

### 13. Dependencies

`rmcp` 3.17 (server, macros, stdio), `tokio`, `serde`, `serde_json`, `schemars` 1, `serde_path_to_error`, `thiserror`, `tracing`, `tracing-subscriber`, `tempfile`, and `quick-xml` 0.42 and `zip` 9 in the versions that `guitarpro` uses. All are licensed under MIT or Apache-2.0. `zip` 9.10 requires Rust 1.89, so this is the `rust-version`.

### 14. Tests

- **Unit tests** next to the code, as the guidelines require.
- **Tool tests** with an `rmcp` client connected in the same process.
- **Process test** that starts the program, calls every tool, and checks that every line on stdout is a JSON-RPC message.
- **Fixtures** are built in code, so no file of unclear origin enters the repository. A builder creates a song that uses every attribute once.
- **Local corpus:** If `GUITAR_PRO_MCP_CORPUS` names a folder, an additional test opens every file in it, writes the measures back, saves in each format and checks the loss report. The `test` folder of the crate's repository is a good corpus. Its files are not copied, because their licences are not documented.

## Risks / Trade-offs

- **[Guitar Pro may refuse files that the crate can read]** The crate writes no other archive entries than the score, and nothing in its documentation says that Guitar Pro opens the result. → The server adds `VERSION` and keeps the entries of the source. A manual check in Guitar Pro is part of the tasks and must happen before the first release.
- **[The git dependency may disappear or change]** → The commit is pinned, and `Cargo.lock` is committed. An update is a separate commit with all round-trip tests.
- **[A damaged `.gpx` file can reserve up to 2 GB per embedded file]** The size is inside the packed data, which the crate does not expose. → macOS and Linux normally only reserve such memory without using it. Where the reservation fails, the server ends. A fix belongs in the crate.
- **[The comparison may miss a loss or report a false one]** → The corpus test checks the reports of all conversions. In doubt, the comparison reports the difference.
- **[The volume of MuseScore files]** The crate does not write the usual volume of 104 and reads 95 if it is missing. → Accepted and described in the README, because otherwise every conversion would report a loss.
- **[Editing `.gpx` files in place always reports lost display settings]** The crate gives no access to them. → The message suggests saving as `.gp` or using `update_file_metadata`.
- **[Songs that are not saved are lost when the client ends the server]** → `list_songs` shows unsaved changes, and the server instructions mention `save_song`.
- **[Path checks and file access are separate steps]** A local program could replace a folder by a link in between. → Accepted, because such a program already has the rights of the user.

## Migration Plan

There is no earlier version to migrate from. Users build the program with `cargo install --path .` and add it to the configuration of their MCP client. To remove it, they delete this entry. Song files need no conversion.

## Open Questions

- Does Guitar Pro 7 or 8 open the `.gp` files that the server writes for new songs, without style sheet and views? If not, the server needs default versions of these entries.
- Should the problems found in the crate be reported to its author: the output to stdout, the GPX reader, the lost tempo changes and the missing archive entries? This needs the consent of the project owner, because reports are public.
