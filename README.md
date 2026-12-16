# mzk

Set MZK_JAMENDO_RETRY=1 for one optional retry during mzk p metadata lookup. See [network policy](docs/PROVIDER.md).

For integrations see [machine v1](docs/MACHINE.md). Human commands and the tray share the same player.

Play a song from the Windows notification area or the command line. Both use the same detached mpv player. Start music in a terminal, close the terminal and pause or switch songs from the tray.

[简体中文](README.zh-CN.md) · [Releases](https://github.com/styayur/mzk/releases) · [Verification](docs/VERIFICATION.md)

**[0.1.0-alpha.4](https://github.com/styayur/mzk/releases/tag/v0.1.0-alpha.4) · Alpha.** Download and extract the ZIP for your platform. The CLI supports Windows and Linux x86-64. The Windows archive also includes a system tray application. See the verification record for live streaming and speaker checks.

## Start from the desktop

1. Install a trusted [mpv build](https://mpv.io/installation/) **0.40 or newer** with audio output and JSON IPC. Put its directory on an absolute PATH entry or set `MZK_MPV` to the absolute executable path. You can use **Edit environment variables for your account** in Windows and restart mzk. The app never downloads or bundles mpv.
2. Double-click `mzk-tray.exe`. Choose **Local music → + Folder** and select your music directory. No shell or Jamendo credentials are needed. You can also launch it with `mzk tray` in a Windows terminal.
3. Search by title, artist or album. Press Enter to search and double-click a song to play. Clear the search and submit again to rescan all folders. Previous and Next move through the current page, wrapping at the ends. **Mix local** plays one random song from the entire local library. Playback ends at the end of the song.
4. Close the window or press Esc to hide it. Left-click the tray icon or launch again to reopen. Right-click the icon for quick controls. Exiting the tray keeps the current song playing. Use **Stop** to end playback.

The interface uses Chinese or English according to the Windows display language. It does not install a startup task. After configuring Jamendo, use the source selector to browse online results and see links and license details.

## Local music and playback controls

The CLI runs in your preferred shell. Substitute your own music folder.

```sh
mzk library add "$HOME/Music"
mzk library list
mzk local
mzk local "moonlight"
mzk local "moonlight" --play 1
mzk local --page 2
mzk local --shuffle
mzk player status
mzk player pause
mzk player resume
mzk player toggle
mzk player stop
mzk library remove "$HOME/Music"
```

On Windows, try `mzk library add "D:\Music"`. Each page holds up to 40 songs. Result numbers start at 1 and continue across pages. Repeat the query with `--play N` to play its Nth match. Recheck the numbers after changing files. Use `mzk local "moonlight" --shuffle` to pick one matching track at random. Removing a folder from the library leaves all files in place.

- Searches rescan on demand. Supported extensions include MP3, FLAC, WAV, M4A, AAC, Ogg and Opus. Decoding depends on mpv. Names come from layouts like `Artist - Title.flac` and `Artist/Album/01 Title.mp3`. Embedded tags are not read.
- Matching uses Unicode normalization and lowercase mapping, preferring exact hits. Scanning supports up to 64 folders and 32 subdirectory levels. A scan over 100,000 entries fails with a request to narrow the selection. Links, reparse points and playlist extensions are skipped. Select local drive paths on Windows.
- Choose trusted music folders. Local searches never send filenames or queries to Jamendo. Playback controls work without credentials or another search and target only the verified player.

## Jamendo streaming

Register an application at the [Jamendo developer portal](https://devportal.jamendo.com/), accept its terms and set your own `JAMENDO_CLIENT_ID`. For desktop launches set it in your user environment. mzk does not load `.env` files. Read the [provider conditions](docs/PROVIDER.md) before use. This integration is for **personal, non-commercial listening**.

| Action | Command |
| --- | --- |
| Automatic literal match | `mzk p "Clair de lune"` |
| Browse results | `mzk search "piano" --page 2` |
| Weekly favorites grouped by artist | `mzk discover` |
| Browse a genre or instrument | `mzk discover jazz` |
| Play a specific track | `mzk track <ID>` with a numeric ID from the results |

Each browsed page makes one request for up to 40 tracks. Results retain provider order and exclude missing attribution, untrusted stream addresses and unsupported licenses. Jamendo focuses on independent music and may lack a particular work or artist.

`mzk p` still searches the original text, scores grapheme overlap, contiguous fragments, edit distance and subsequences, then samples among strong matches. If none qualify it tries at most one fragment. No intent analysis or LLM is used. Quote the input as a single argument. Use `mzk p -- "--help"` for help-like text. Blank searches, more than 256 graphemes or more than 4096 UTF-8 bytes are rejected.

Playback prints actual metadata after confirmation. This is an illustrative Jamendo result.

```text
playing Artist — Track
Jamendo · https://www.jamendo.com/track/TRACK_ID
License: https://creativecommons.org/licenses/by/4.0/ (unmodified stream)
```

## Build and verify

Install Rust stable and the native build tools. CI targets Windows MSVC and Linux GNU x86-64. Use the MSVC build tools and SDK on Windows, or a C compiler and CMake on Linux.

```sh
git clone https://github.com/styayur/mzk.git
cd mzk
cargo build --release --locked --bin mzk
# Windows
cargo build --release --locked --bin mzk-tray
```

Executables appear in `target/release`. Add its directory to PATH to use the CLI anywhere. Windows builds are unsigned. For [release archives](https://github.com/styayur/mzk/releases), compare the SHA-256 with the adjacent checksum file before extracting.

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets --all-features
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
```

[CI](https://github.com/styayur/mzk/actions/workflows/ci.yml) checks both platforms. The synthetic player built by `test-support` stays out of release packages. See [verification](docs/VERIFICATION.md) for separate live service, real mpv and interactive desktop checks.

## Privacy, recovery and license

- Windows keeps preferences and runtime state under `%LOCALAPPDATA%\mzk`. Linux uses `$XDG_CONFIG_HOME/mzk` or `~/.config/mzk` for preferences and `$XDG_RUNTIME_DIR/mzk-UID` for runtime files, falling back to the OS temporary directory. Library edits save the registered paths in `library.json` and use `library.lock`. Playback uses `player.json`, `launch.lock` and temporary Linux sockets.
- No persistent search history, song index, stream addresses, telemetry or audio copies. Jamendo receives online requests directly. mpv contacts stream servers. Same-user process inspectors may see the initial path or stream URL.
- Process and IPC identity checks protect the shared player. A failed replacement may interrupt the old track. There is no rollback or gapless guarantee. Playback confirmation requires decoded audio, the selected path and an active, unpaused player. Audible output requires separate verification. See [security and recovery](SECURITY.md) for corrupt state or identity conflicts. Never terminate all processes named mpv.
- Exit codes are 0 for success, 1 for operational failure and 2 for invalid arguments. Set `MZK_DIAGNOSTICS=1` for playback timings, request counts and player reuse. Include OS, mpv version and redacted diagnostics in [issues](https://github.com/styayur/mzk/issues).

First-party software and documentation are [MIT licensed](LICENSE). Music, mpv and other dependencies retain their own licenses. See [third-party boundaries](THIRD_PARTY.md).
