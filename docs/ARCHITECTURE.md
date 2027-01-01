# Architecture

## Entry points and catalog

The CLI and Windows tray use `src/catalog.rs` and the same player IPC. A `Song` distinguishes a selected local file from a licensed Jamendo stream. Local folders, local search strings and local results stay on the local path. Online access requires an explicit Jamendo command or view.

The Windows subsystem executable `mzk-tray.exe` opens the library directly. `mzk tray` starts the current executable in the background with `tray --foreground`. The launcher keeps the client ID for that process and closes the process handle. A session-local mutex prevents duplicate icons. The Win32 thread handles the window, notification icon and menus. A worker thread serializes scans, HTTP, launches and player commands. Numeric window messages wake the UI to read typed replies from a channel. Closing the window hides it. The tray can exit without stopping playback.

The visible window samples the verified player's pause state and path every two seconds when idle. It identifies tracks from the current page or the tray's active song in memory. A song launched elsewhere may show only player status. The app never renders a raw IPC stream URL. Previous and Next wrap within the current page. Local shuffle chooses one song from all registered directories. No automatic advance runs after EOF.

`src/folders.rs` saves up to 64 absolute Unicode folder paths in a JSON array (64 KiB maximum). Edits use a separate lock and a same-directory temporary file followed by rename. Malformed preferences are retained. On Windows these files live beside player state. Linux uses `$XDG_CONFIG_HOME/mzk` or `~/.config/mzk`. A disconnected folder can be unregistered. Removal never changes its contents.

`src/library.rs` rescans on demand. It checks ancestors, skips symbolic links and Windows reparse points, deduplicates overlapping roots, stops descending after 32 subdirectory levels and rejects scans beyond 100,000 entries. It infers track fields from filenames and directories without opening audio. Local matching uses normalized literal substrings and stable path order within each rank, with exact matches first. CLI numbers refer to the current scan and query. The tray keeps one page of up to 40 entries and rechecks the selected file before playing it. Playlist extensions and explicit Windows network/device paths are excluded. The scanner assumes trusted directories and does not prevent a local attacker from replacing files during playback.

## Automatic Jamendo selection

`clap → Jamendo search → in-memory score/filter → weighted random draw → player lock → verified IPC or detached mpv → playback confirmation → attribution → CLI exit`.

`mzk p` accepts up to 256 extended grapheme clusters and 4096 bytes. Original text is passed to the first search without semantic interpretation. `src/matching.rs` creates NFKC/lowercase/NFKC copies for scoring, with at most 256 graphemes per field. It computes normalized edit similarity, set overlap, LCS and longest contiguous match in bounded quadratic time. Metadata fields combine by the maximum of title, 0.85 × artist and 0.70 × album. Tags and lyrics are not requested.

Candidates need valid provider metadata, recognized CC license, attribution URL, positive duration and a trusted HTTPS stream URL. Scores below 0.48 are excluded; scores more than 0.22 below the best are excluded. Remaining candidates use softmax temperature 0.14. Duplicate IDs are collapsed. Production uses rand's OS-seeded thread RNG; tests seed StdRng. No ranking data survives the process.

If selection is empty, one random contiguous fragment of 2–12 original graphemes is searched, only for inputs of at least four graphemes. No repeated single-character searches. The fallback query becomes the scoring query, so it can broaden relevance. A whitespace-only fragment is abandoned. There is no discovery call, retry loop, semantic query transformation or address-resolution call.

## Provider and network

Explicit browsing uses one request per action. Search respects provider relevance. The weekly view groups by artist. Genre or instrument browsing uses tags with a weekly boost. ID lookup requires the matching numeric ID. Each view preserves response order, collapses duplicate IDs and enforces eligibility before exposing candidates. No automatic scoring or fallback applies to explicit browsing. See [provider details](PROVIDER.md).

`src/provider.rs` reuses a TLS client for the initial requests. The connection timeout is 2 seconds and the entire request, including the response body, has a 6-second deadline. Redirects and automatic HTTP client retries are disabled. The response is capped at 1 MiB and 40 results. Failures use local messages that omit response bodies, server messages and request URLs.

A match normally takes one API request. A fragment search can bring the total to two. With [optional recovery](PROVIDER.md), the two searches share one retry, for at most three requests. That retry uses a fresh connection pool with a 6-second connection timeout and a 10-second total deadline. No address-resolution or audio preflight request is made. mpv handles the separate audio stream and its redirects.

## State, ownership and serialization

`mzk player` and tray controls share the existing launch lock and the same peer, birth and mpv PID checks. They issue only the requested operation, never start a player and never forcibly retire a stale endpoint. Pause and resume require a matching readback. Stop sends quit and waits for the recorded generation to exit. A missing or expired player reports stopped for status and stop. Other controls report an error. The verified control transaction has a three-second deadline.

`src/player/mod.rs` acquires an OS file lock across lookup/start/replace/confirmation; contention returns an error without waiting indefinitely. Network search happens before this lock. State contains only PID, process creation identity, executable path and a 128-bit random endpoint token. Invalid JSON fails closed. Startup failures terminate only the newly created child through its retained handle; reuse never terminates a PID by name or sends commands before verification. Stale IPC recovery rechecks the recorded generation and executable on a process-bound handle before retiring it. Endpoint names derive from validated tokens, not arbitrary saved paths.

Linux uses a per-UID 0700 directory, validates owner/mode/no symlink, applies child umask 077, uses Unix sockets and checks peer credentials. `/proc/PID/stat` start time together with the kernel boot ID distinguishes generations and excludes zombies. Windows creates a protected current-user directory DACL, rejects reparse directories and uses mpv's restricted, local named pipes. `GetNamedPipeServerProcessId` and process creation FILETIME identify the peer. The IPC `pid` property must also agree. Same-user malicious state edits are outside the boundary.

A dead or reused PID allows stale state cleanup. If IPC is unavailable, recovery validates creation identity and executable again using a Windows process handle or Linux pidfd, terminates only that bound generation and confirms exit before starting a replacement. Identity mismatches or unsupported pidfd recovery fail closed. Linux stale-IPC recovery requires kernel pidfd support (5.3+); ordinary playback does not. If mpv exits during a replacement race, that invocation may fail; the next command recovers. Stale files after natural exit are cleaned lazily, since no cleanup daemon is kept alive.

## Player lifecycle and confirmation

`src/player/platform.rs` starts Linux mpv in a new session (`setsid`) with null standard streams. Windows uses `CreateProcessW` with DETACHED_PROCESS / CREATE_NEW_PROCESS_GROUP, null standard handles and **bInheritHandles=false**; it removes the provider client ID from the child's environment. No shell is used. The current terminal can exit independently. A platform API process handle is closed without terminating playback.

mpv starts with the selected absolute file path or validated stream URL, idle=no, keep-open=no, no loops, no video/window/terminal/OSC/OSD, no user config/scripts/ytdl, no automatic sidecar loading, no watch-later resume, no unsafe playlist/reference loading and no disk cache. IPC sets pause=false and confirms the exact selected path, decoded audio parameters, core-idle=false and pause=false. Startup paths and URLs can be visible to same-user process inspectors. mzk omits the client ID from mpv's environment, including the version probe.

`src/player/ipc.rs` frames JSON by newline, caps incoming frames at 64 KiB, correlates request IDs and ignores unrelated command replies. Replacement must receive its successful command reply, a new start-file then file-loaded event, followed by equivalent readiness queries. An end-file after start-file or command rejection fails. A 12 s launch/replacement confirmation deadline includes IPC operations, with up to 1 s for the initial reuse identity handshake and up to 2 s to retire a stale process. `playing` is printed only after confirmation. A late device or network failure can still occur after success.

The player stops naturally at EOF or loading failure; no idle daemon is used. Replacing a playing track can stop it even if the new URL fails. This MVP provides no transactional rollback. A hard crash between OS process creation and state writing can leave an unrecorded player; identify it by its `--input-ipc-server` token before any manual action. No system can infer ownership safely from the name mpv alone.

## Dependencies

clap handles argument errors; Tokio supplies async networking/IPC; reqwest handles bounded HTTPS; serde handles API/IPC JSON; Unicode crates provide normalization and graphemes; rand provides sampling. anyhow supplies contextual errors. libc/windows-sys expose only required lifecycle, identity and security calls. tempfile is test-only. There is no matching framework, database, HTTP control server or audio decoder in mzk. reqwest's rustls backend brings a native cryptographic build dependency (AWS-LC/CMake); this is TLS, not an audio engine.
