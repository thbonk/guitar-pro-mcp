# Development Guidelines

## File headers

Each source file shall have the following file header.

```rust
//
//   <file name>
//   <module name>
//
//   Created by <author> on <yyyy-mm-dd>.
//   Copyright <yyyy> Thomas Bonk <thomas@meandmymac.de>
//
//   Licensed under the Apache License, Version 2.0 (the "License");
//   you may not use this file except in compliance with the License.
//   You may obtain a copy of the License at
//
//       http://www.apache.org/licenses/LICENSE-2.0
//
//   Unless required by applicable law or agreed to in writing, software
//   distributed under the License is distributed on an "AS IS" BASIS,
//   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//   See the License for the specific language governing permissions and
//   limitations under the License.
//
```

## Toolchain

- Use the stable toolchain and Rust edition 2024. Do not depend on nightly features.
- Declare the minimum supported version as `rust-version` in `Cargo.toml`. It must not be lower than what the dependencies require.
- Commit `Cargo.lock`. This project ships a binary, so builds must be reproducible.

Run these checks before every commit. All of them must pass:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

## Lints

Configure lints in `Cargo.toml`, so that they apply to every build:

```toml
[lints.rust]
unsafe_code = "forbid"

[lints.clippy]
dbg_macro = "deny"
expect_used = "deny"
panic = "deny"
print_stdout = "deny"
unwrap_used = "deny"
```

Allow the panicking calls in tests with a `clippy.toml`:

```toml
allow-expect-in-tests = true
allow-panic-in-tests = true
allow-unwrap-in-tests = true
```

If a lint has to be suppressed, use `#[expect(..., reason = "...")]` on the smallest possible scope. Unlike `#[allow]`, it warns once the suppression is no longer needed.

## Architecture

Keep three concerns apart, with dependencies pointing downwards only:

| Layer | Responsibility | Must not |
| --- | --- | --- |
| MCP | Tool definitions, parameter schemas, mapping results and errors to MCP responses | Contain editing logic |
| Domain | Reading, creating and updating songs | Know about MCP or the file system |
| Storage | Path checks, format detection, loading and saving files | Know about MCP |

- Keep `main.rs` small: set up logging, build the server, start the transport. Everything else belongs in the library crate, where it can be tested.
- Use `guitarpro` types internally, but do not expose them in tool schemas. Define separate parameter and result types, so that an update of the crate does not change the tool interface.
- Default to private. Use `pub(crate)` for sharing between modules and `pub` only where it is needed.

## Code style

- `rustfmt` with default settings decides all formatting questions.
- Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/) for naming and conversions (`as_`, `to_`, `into_`).
- Make invalid states unrepresentable. Prefer enums to boolean parameters and strings, and newtypes to bare integers where values are easily confused, such as track, measure and string numbers.
- Match enums exhaustively. Avoid `_ =>` for enums defined in this project, so that the compiler reports every place a new variant affects.
- Use `TryFrom` for conversions that can lose data. Use `as` only if the conversion is provably lossless and `From` is not available.
- Borrow in parameters (`&str`, `&[T]`, `&Path`). Do not clone just to satisfy the borrow checker.
- Document public items with `///`, including an `# Errors` section for fallible functions. Comments explain why, not what.

State in every interface whether an index is zero-based or one-based. Tools use one-based track, measure and string numbers, as Guitar Pro shows them. Convert to zero-based indices once, in the MCP layer.

## Error handling

- Return `Result` for everything that can fail at runtime. Do not use `unwrap`, `expect`, `panic!` or unchecked indexing outside of tests; use `get()` for indices that come from a file or a client.
- Define error types with `thiserror` and keep the cause with `#[source]` or `#[from]`.
- Do not discard errors with `let _ =` or `.ok()` without a comment that explains why this is safe.
- Write messages the client can act on: name the track, measure or file concerned, and the valid range.

MCP distinguishes between two kinds of failure. Choosing the wrong one hides the message from the client:

| Situation | Return value |
| --- | --- |
| The tool ran but failed: file not found, track out of range, unsupported format | `Ok(CallToolResult::error(...))` |
| The request itself cannot be processed: malformed request, server unable to operate | `Err(ErrorData)` |

## MCP server

The server is built with [`rmcp`](https://docs.rs/rmcp), the official Rust SDK, and communicates over stdio.

- **Never write to stdout.** It carries the protocol, and any other output corrupts it. Write logs to stderr using `tracing`.
- Give each tool one clear purpose and a `verb_noun` name, such as `read_song`.
- Write tool descriptions and parameter doc comments for the model that calls the tool. They end up in the schema and are its only documentation.
- Set the annotations `read_only_hint` and `destructive_hint` correctly. Clients may use them to decide whether to ask the user for confirmation.
- Keep results small. Return an overview first and let the client request individual tracks or measure ranges.

```rust
#[derive(Debug, Deserialize, JsonSchema)]
struct ReadTrackParams {
    /// Path of the Guitar Pro file, relative to the workspace directory.
    path: String,
    /// One-based track number.
    track: usize,
}

#[tool_router(server_handler)]
impl GuitarProServer {
    /// Read the name, tuning and measure count of a single track.
    #[tool(annotations(read_only_hint = true))]
    async fn read_track(
        &self,
        Parameters(params): Parameters<ReadTrackParams>,
    ) -> Result<CallToolResult, ErrorData> {
        match self.track_summary(&params.path, params.track).await {
            Ok(summary) => Ok(CallToolResult::success(vec![ContentBlock::text(summary)])),
            Err(error) => Ok(CallToolResult::error(vec![ContentBlock::text(
                error.to_string(),
            )])),
        }
    }
}
```

### Async code

- Parsing and writing songs is synchronous, CPU-bound work. Run it in `tokio::task::spawn_blocking`.
- Do not hold a lock across an `.await`.

## Guitar Pro files

Files and paths come from outside and are untrusted.

### Reading

- Check the file size against a limit before loading the file into memory.
- Resolve paths with `canonicalize` and reject everything outside the configured workspace directory, including targets of symbolic links. For a new file, check its parent directory.
- Expect the parser to panic on damaged files. `guitarpro` returns `GpResult`, but also contains panicking calls. Convert the `JoinError` of `spawn_blocking` into a tool error, and do not set `panic = "abort"`, because that would end the whole server.
- Discard a `Song` if reading it failed. The `read_*` methods fill it step by step, so it may be incomplete.

### Writing

- Never overwrite an existing file unless the client explicitly asks for it.
- Save atomically: write to a temporary file in the target directory, then rename it. An error must not leave a damaged file behind.
- Report data loss. Not every format can store everything, so return the result of `Song::write_losses` when writing GP3, GP4 or GP5.
- Do not change the format silently. Save in the format of the source file unless the client requests another one.

## Testing

- Write the test together with the code. A bug fix starts with a test that reproduces the bug.
- Put unit tests in a `#[cfg(test)] mod tests` block next to the code, and tests of the public interface in `tests/`.
- Name tests after the expected behaviour, for example `rejects_path_outside_workspace`.
- Test every supported format with a round trip: read, write, read again, compare. Compare the musical content, not the bytes.
- Cover failures as well: empty, truncated and wrongly named files, and indices that are out of range.
- Write files to a temporary directory only, never to the fixtures.
- Use only fixtures that may be redistributed. Do not commit tabs of copyrighted songs; create small files for the case under test.

## Dependencies

- Prefer the standard library. Add a crate only if it saves substantial work and is actively maintained.
- Check that the licence is compatible with Apache-2.0.
- Enable only the features that are needed.
- Keep `guitarpro` updates in a separate commit and run the round-trip tests. The crate is at version 0.x, so minor releases may contain breaking changes.

## Commits and reviews

- Use [Conventional Commits](https://www.conventionalcommits.org/), for example `feat: add tool to transpose a track`.
- Make one logical change per commit, and keep every commit buildable.
- Plan larger changes as an OpenSpec proposal in `openspec/changes/` before implementing them.

Before requesting a review, make sure that:

- [ ] formatting, Clippy and tests pass
- [ ] new source files have the file header
- [ ] new behaviour and its failure cases are tested
- [ ] tool descriptions and the README match the behaviour
