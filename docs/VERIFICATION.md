# Verification record

## Alpha 4

Loopback tests exercise 503 recovery, the shared original/fragment retry budget, timeout exhaustion, Retry-After and permanent failures. Tests use synthetic data. For a separate live check set JAMENDO_CLIENT_ID privately, MZK_DIAGNOSTICS=1 and MZK_JAMENDO_RETRY=1, run mzk p piano and inspect only timings, player status and counts. Do not publish raw output.

## Alpha 3 live checks (Windows, 2026-12-16)

The Alpha 2 binary rejected official mpv v0.42.0. The first candidate decoded a Unicode WAV through WASAPI but timed out comparing its drive path against the verbatim path. Both regressions have targeted tests.

Separate live requests with a user-provided environment credential returned 40 distinct-page results per search page, weekly results and jazz results. Earlier requests intermittently failed. A real track lookup reached confirmed playback and stop. These are observations of a development build, independent of CI and speaker confirmation. Repeat manually with JAMENDO_CLIENT_ID set and mzk search piano, mzk search piano --page 2, mzk discover, mzk discover jazz and mzk track followed by a returned ID. Stop via mzk player stop. Never publish responses, URLs or credentials.

## 0.1.0-alpha.2 desktop and catalog work, 2026-12-12 (Asia/Shanghai)

Local host was Windows x86-64 with Rust 1.100.1. The default MSVC check failed because `link.exe` was absent. Subsequent checks used the installed `stable-x86_64-pc-windows-gnu` toolchain. These observations cover the local working tree before the version bump and dependency patches. See the [Alpha 2 release](https://github.com/styayur/mzk/releases/tag/v0.1.0-alpha.2) for Windows MSVC and Linux GNU CI evidence tied to the published commit.

The final local run passed formatting, check, both Clippy invocations, the default workspace suite (21 passed, 2 ignored), the all-feature suite (27 passed, 4 ignored) and the optimized build. The separate interactive tray test below also passed with a synthetic player. The other three opt-in tests were left unrun.

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets --all-features
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --workspace
cargo test --locked --all-targets --all-features
cargo build --release --locked --bin mzk --bin mzk-tray --target x86_64-pc-windows-gnu
```

The local catalog tests use synthetic filenames. They cover nested and overlapping folders, Unicode ranking, page numbering, removed files, config corruption and folder removal without deleting music. Jamendo tests use a loopback HTTP server and synthetic data. They check provider ordering, pagination, genre and weekly requests, malformed rows, ID mismatches, attribution, eligibility and redaction. Control tests exercise a synthetic mpv peer with a real Windows process and named pipe.

An early detached-launcher test exceeded its three-second limit (23,836 ms wall time, 9 ms spawn and 49 ms mock confirmation) during overlapping builds. The threshold remains unchanged. A desktop test also exposed a failed CLI pause after tray playback. The worker now awaits jobs inside a running Tokio reactor so Windows can process pending pipe events between actions.

The Windows GUI executable and the detached `mzk tray` command opened a native window displaying synthetic Unicode filenames. A redirected launcher returned while the tray remained open. An isolated Win32 smoke test with 42 empty fixture files verified local pagination and search, opening the menu via tray callback messages, opening and cancelling the folder picker, clearing the input on switching to Jamendo and exiting the tray.

The interactive test runs against an isolated profile, opens the tray, hides and reopens the same window, plays a local fixture, pauses through the CLI, switches tracks through the tray with unchanged player identity, stops and exits. Run it with Windows Explorer active and no existing mzk tray.

```sh
cargo test --locked --features test-support --test tray -- --ignored --nocapture
```

No trusted mpv executable was configured or on PATH, and no registered Jamendo ID was configured. Actual decoding, speaker output, real streaming, a fresh installation, selecting a real folder through the picker and physical mouse interaction still require acceptance testing. No player executable or music was downloaded.

## Historical release record · Alpha 1

Date: 2026-10-27, Asia/Singapore. Version: 0.1.0-alpha.1. Alpha records implemented behavior and explicit gaps; neither a version nor CI success establishes production stability.

### Environment and executed checks

Local host: Windows, Rust/Cargo 1.98.1, actual compiler host x86_64-pc-windows-msvc (`rustc -vV`). A separate rustup shim reports GNU targets, but is not the compiler on PATH. Compiler reports a localized linker informational warning when creating import libraries; Clippy's source checks remain warning-free after repairs. GitHub CI additionally targets Windows MSVC and Linux GNU using stable Rust. WSL Ubuntu has neither Rust nor mpv and is not claimed as a tested host.

Executed during implementation:

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets --all-features
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo build --release --locked --bin mzk
```

An explicit local GNU cross-target build was also attempted and failed because that separate target's core/std libraries were unavailable to the MSVC compiler on PATH. The default native MSVC optimized build passed; this failed target attempt is not counted as platform validation.

Local offline tests: 15 passed (10 unit, 1 executable CLI, 4 independent-process lifecycle tests), three opt-in tests ignored (network, real mpv and CPU measurement). Formatting, check, Clippy, tests and optimized build passed locally. The final Windows MSVC / Linux GNU checks are available in [CI](https://github.com/styayur/mzk/actions/workflows/ci.yml); the release notes link the exact successful run used for publication.

Coverage: literal Unicode/CLI boundaries; normalized ranking and seeded variability; candidate/license filtering; HTTP success, empty, 429/500, malformed JSON, size limit, API rate error and timeout; one-request normal selection, at most two fallback requests, no error retries or credential leakage; IPC framing/size/EOF/error/request IDs/event order/deadline; detached mock surviving the launcher, same-player replacement, rejection without false success, natural mock EOF, stale generation recovery, process-bound retirement of a live stale endpoint, lock contention, corrupt-state retention and refusal to control an unrelated live PID. Linux additionally asserts that the mock player is its own session leader.

The offline detached-process test exposed inherited Windows output handles. The implementation now uses native process creation with bInheritHandles=false; the regression test checks that the launcher returns while its peer remains alive. That is synthetic process/IPC evidence, not mpv evidence.

The [initial CI run](https://github.com/styayur/mzk/actions/runs/40443252736) passed both platforms' format, check, Clippy, offline tests and release builds, then failed when ZIP packaging encountered pre-1980 crate license timestamps. Packaging now clamps those timestamps using the standard ZIP library option; local packaging and archive CRC/checksum checks passed after the repair. Final publication requires the corrected CI run to pass.

### Real service and audio

No registered application client ID is configured. No mpv executable is available on Windows or WSL; no third-party player was installed or downloaded. Therefore real mpv playback, physical audio, shell-close behavior with mpv and full `mzk p` online-to-audio acceptance remain **blocked/unverified**.

A single live read request was attempted using the read-only testing client published on the official authentication page (not saved in source/config). The service returned API code **11**, documented as **Suspended Application**. This metadata test **failed** (harness elapsed 1.33 s); it did not obtain candidates or fetch audio. No alternate shared credentials or bypass were attempted. A valid registered application ID is still required; the official example credential's rejection is not evidence that a registered ID works or fails.

Optional tests, only after installing/trusting the required dependencies:

```sh
# One real API metadata request; does not stream music:
cargo test --locked --lib live_provider_metadata -- --ignored --nocapture
# Installed mpv >=0.40 plus working audio; generated local silent WAV fixtures:
cargo test --locked --features test-support --test real_mpv -- --ignored --nocapture
```

The second test validates decoder/IPC/replacement/EOF with local generated silence, not the Jamendo service or audible output. Never label its result as online playback. For end-to-end manual acceptance: set a registered ID, run `mzk p`, record the actual attributed track and diagnostics, confirm audio, close the terminal, run another command from a fresh terminal, then confirm EOF exit and subsequent stale-state recovery. Inspect only the exact journaled PID/token when stopping a test.

### Performance and request accounting

Synthetic normal selection measured one application API request; empty long-input selection measured at most two; short input measured one. Zero URL-resolution requests. Audio HTTP requests made by mpv are outside these counts. No fake or cached times are substituted for real playback.

One Windows synthetic process run after the handle-inheritance repair measured launcher-wall 742 ms, native spawn 14 ms and mock confirmation 50 ms. This is a **single debug/mock sample**, excluding provider search, and has no audio/network predictive value. Cold online start, existing-player online switch, end-to-end confirmation P50/P95: **unmeasured**. Targets remain P50 about 2.5 s and P95 about 5 s under healthy network conditions.

Local CPU measurement: Windows, AMD Ryzen 7 H 255, Rust 1.98.1 release profile, query `Clair de lune`, 40 synthetic licensed candidates titled `Clair de lune piano N`, 100 selections, fixed RNG seed 42. Scoring/selection P50 **824 µs**, P95 **1011 µs**. This includes filtering and sampling but no networking or mpv. Reproduce with `cargo test --release --locked --lib scoring_measurement -- --ignored --nocapture`; machine load affects results.

English and Chinese READMEs were rendered through GitHub's GFM API and inspected in installed Chrome at 1280 px and 390 px. All four viewport checks had no page-level horizontal overflow; code blocks scroll locally. Local README links resolved. These are documentation renderings, not product UI or playback evidence.

Diagnostics on success report search_ms (including fallback and scoring), resolve_ms=0 (no resolver call), launch_ms (OS creation only), confirm_ms (IPC readiness/replacement) and time_to_playing_ms (invocation work through confirmation), plus api_requests and reused. Cold-start version checking belongs to total time, not launch_ms. Version detection itself launches a short-lived mpv process, not a second audio player. Capture cold and reused samples separately; preserve real elapsed values and sample counts.

### Known limits and safety boundaries

- There is no proof of speaker output or an assurance against failures after confirmation.
- A player with conflicting identity fails closed; there is no process-name kill, watchdog, rollback or transactional switch.
- Hard crashes can leave incomplete metadata or a narrow unjournaled child; see SECURITY.md.
- Same-user tampering and malicious executables are outside the boundary. Unknown license/CDN formats fail conservatively.
- No continuous rate budget across commands, signed binaries, cross-architecture release or offline catalog exists.
- Real playback and terminal-close acceptance must be completed before stronger maturity claims.
