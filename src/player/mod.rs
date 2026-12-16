mod ipc;
pub mod platform;

use anyhow::{Context, Result, bail};
use ipc::Ipc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

const CONFIRM: Duration = Duration::from_secs(12);

#[derive(Serialize, Deserialize)]
struct State {
    pid: u32,
    birth: String,
    token: String,
    executable: PathBuf,
}

impl State {
    fn alive(&self) -> Result<bool> {
        match platform::birth(self.pid) {
            Ok(birth) => Ok(birth == self.birth),
            Err(_) if platform::definitely_exited(self.pid) => Ok(false),
            Err(_) => bail!("cannot establish whether the recorded player exited"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, clap::ValueEnum)]
pub enum Control {
    Status,
    Pause,
    Resume,
    Toggle,
    Stop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Stopped,
    Playing,
    Paused,
}

impl Status {
    fn from_pause(paused: bool) -> Self {
        if paused { Self::Paused } else { Self::Playing }
    }
}

/// Control the existing player without looking up or launching an executable.
pub async fn control(action: Control) -> Result<Status> {
    Session::new()?.control(action).await
}

/// Read pause state and track under one lock. Never log or persist the private path/URL.
pub async fn snapshot() -> Result<(Status, Option<String>)> {
    Session::new()?.snapshot().await
}

#[derive(Debug)]
pub struct Playback {
    pub reused: bool,
    pub launch_ms: u128,
    pub confirm_ms: u128,
}
pub struct Player {
    session: Session,
    executable: PathBuf,
}

pub struct Session {
    dir: PathBuf,
}

struct LaunchLock(File);

impl Drop for LaunchLock {
    fn drop(&mut self) {
        // A parallel fork can retain a duplicate until exec. End the critical
        // section explicitly instead of waiting for the last descriptor to close.
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
#[test]
fn playback_lock_ends_even_if_a_duplicate_handle_remains_open() {
    let temp = tempfile::tempdir().unwrap();
    let session = Session {
        dir: temp.path().join("run"),
    };
    let guard = session.lock().unwrap();
    let duplicate = guard.0.try_clone().unwrap();
    assert!(session.lock().is_err());
    drop(guard);
    let _next = session.lock().unwrap();
    drop(duplicate);
}

pub fn executable() -> Result<PathBuf> {
    if let Some(value) = std::env::var_os("MZK_MPV") {
        let path = PathBuf::from(value);
        if !path.is_absolute() || !path.is_file() {
            bail!("MZK_MPV must be an absolute path to a trusted mpv executable");
        }
        return Ok(path);
    }
    let name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute()).map(|p| p.join(name)).find(|p| p.is_file())
        .context("mpv is not installed: install mpv >= 0.40 from https://mpv.io/installation/ and add it to PATH, or set MZK_MPV")
}

pub async fn check_version(executable: &Path) -> Result<()> {
    let mut command = Command::new(executable);
    command
        .args(["--no-config", "--version"])
        .env_remove("JAMENDO_CLIENT_ID")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut command = tokio::process::Command::from(command);
    command.kill_on_drop(true);
    let output = timeout(Duration::from_secs(2), command.output())
        .await
        .context("mpv version check timed out")?
        .context("could not run mpv; check installation")?;
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text
        .lines()
        .next()
        .unwrap_or("")
        .strip_prefix("mpv ")
        .unwrap_or("");
    if !output.status.success() || !supported_version(version) {
        bail!("mpv >= 0.40 is required (including restricted Windows IPC)");
    }
    Ok(())
}
#[test]
fn mpv_versions() {
    assert!(supported_version("v0.42.0"));
    assert!(supported_version("0.40.0"));
    assert!(!supported_version("v0.39.9"));
    assert!(!supported_version("vv1.2"));
}
fn supported_version(version: &str) -> bool {
    let version = version.strip_prefix('v').unwrap_or(version);
    let nums: Vec<_> = version.split('.').take(2).map(str::parse::<u32>).collect();
    matches!(nums.as_slice(), [Ok(major), Ok(minor)] if *major > 0 || *minor >= 40)
}

impl Session {
    fn new() -> Result<Self> {
        Ok(Self {
            dir: platform::runtime_path()?,
        })
    }

    fn lock(&self) -> Result<LaunchLock> {
        platform::secure_dir(&self.dir)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.dir.join("launch.lock"))?;
        file.try_lock()
            .context("another mzk invocation is changing playback; try again when it finishes")?;
        Ok(LaunchLock(file))
    }

    fn read_state(&self) -> Result<Option<State>> {
        let path = self.dir.join("player.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        if std::fs::metadata(&path)?.len() > 2048 {
            bail!("invalid runtime state; inspect player.json manually");
        }
        let state: State = serde_json::from_slice(&std::fs::read(path)?)
            .context("invalid runtime state; inspect player.json manually")?;
        if !state.executable.is_absolute()
            || state.token.len() != 32
            || !state.token.bytes().all(|c| c.is_ascii_hexdigit())
            || state.pid == 0
        {
            bail!("invalid player identity in runtime state");
        }
        Ok(Some(state))
    }

    fn live_state(&self) -> Result<Option<State>> {
        if let Some(state) = self.read_state()? {
            if state.alive()? {
                return Ok(Some(state));
            }
            self.clear(&state)?;
        }
        Ok(None)
    }

    fn clear(&self, state: &State) -> Result<()> {
        match std::fs::remove_file(self.dir.join("player.json")) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(platform::endpoint(&self.dir, &state.token));
        }
        #[cfg(windows)]
        let _ = state;
        Ok(())
    }

    async fn verified(&self, state: &State) -> Result<Ipc<platform::Stream>> {
        let stream = platform::connect(&platform::endpoint(&self.dir, &state.token)).await?;
        if platform::peer_pid(&stream)? != state.pid || platform::birth(state.pid)? != state.birth {
            bail!("IPC process identity mismatch; refusing to control this player");
        }
        let mut ipc = Ipc::new(stream);
        if ipc.command(json!(["get_property", "pid"])).await?.as_u64() != Some(state.pid as u64) {
            bail!("mpv identity check failed");
        }
        Ok(ipc)
    }

    // A control operation never launches or forcibly retires a player, even when
    // the recorded process is live but its IPC endpoint is unavailable.
    async fn with_player<T>(
        &self,
        run: impl AsyncFnOnce(State, Ipc<platform::Stream>) -> Result<T>,
    ) -> Result<Option<T>> {
        let _guard = self.lock()?;
        let Some(state) = self.live_state()? else {
            return Ok(None);
        };
        timeout(Duration::from_secs(3), async {
            let ipc = self.verified(&state).await?;
            run(state, ipc).await.map(Some)
        })
        .await
        .context("mpv control timed out")?
    }

    pub async fn snapshot(&self) -> Result<(Status, Option<String>)> {
        let snapshot = self
            .with_player(async |_, mut ipc| {
                let status = Status::from_pause(ipc.paused().await?);
                let path = ipc
                    .command(json!(["get_property", "path"]))
                    .await?
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("mpv returned an invalid track path")?
                    .to_owned();
                Ok((status, Some(path)))
            })
            .await?;
        Ok(snapshot.unwrap_or((Status::Stopped, None)))
    }

    pub async fn control(&self, action: Control) -> Result<Status> {
        let status = self
            .with_player(async |state, mut ipc| {
                let target = match action {
                    Control::Status => None,
                    Control::Pause => Some(true),
                    Control::Resume => Some(false),
                    Control::Toggle => Some(!ipc.paused().await?),
                    Control::Stop => {
                        // mpv can close IPC before replying. Confirm process exit instead.
                        ipc.send(json!(["quit"])).await?;
                        drop(ipc);
                        while state.alive()? {
                            sleep(Duration::from_millis(30)).await;
                        }
                        self.clear(&state)?;
                        return Ok(Status::Stopped);
                    }
                };
                if let Some(pause) = target {
                    ipc.command(json!(["set_property", "pause", pause])).await?;
                }
                let paused = ipc.paused().await?;
                if target.is_some_and(|expected| expected != paused) {
                    bail!("mpv did not confirm the requested pause state");
                }
                Ok(Status::from_pause(paused))
            })
            .await?;
        match status {
            Some(value) => Ok(value),
            None if matches!(action, Control::Status | Control::Stop) => Ok(Status::Stopped),
            None => bail!("no managed player is running"),
        }
    }
}

// mpv on Windows reports canonical drive paths without Rust's verbatim prefix.
pub fn same_source(expected: &str, actual: &str) -> bool {
    if expected == actual {
        return true;
    }
    #[cfg(windows)]
    if let Some(path) = expected.strip_prefix(r"\\?\") {
        return path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && path.get(1..3) == Some(":\\")
            && path == actual;
    }
    false
}
#[cfg(windows)]
#[test]
fn windows_mpv_path() {
    assert!(same_source(r"\\?\D:\曲库\月.wav", r"D:\曲库\月.wav"));
    assert!(!same_source(r"\\?\D:\曲库\月.wav", r"D:\曲库\日.wav"));
    assert!(!same_source("https://example/a", "https://example/b"));
}
impl Player {
    #[cfg(feature = "test-support")]
    pub fn isolated(executable: PathBuf, dir: PathBuf) -> Self {
        Self {
            executable,
            session: Session { dir },
        }
    }
    pub fn new(executable: PathBuf) -> Result<Self> {
        Ok(Self {
            session: Session::new()?,
            executable,
        })
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    async fn ready(ipc: &mut Ipc<platform::Stream>, url: &str) -> Result<()> {
        loop {
            let path = ipc.command(json!(["get_property", "path"])).await;
            let audio = ipc.command(json!(["get_property", "audio-params"])).await;
            if path.is_ok_and(|p| p.as_str().is_some_and(|s| same_source(url, s)))
                && audio.is_ok_and(|a| a.is_object())
            {
                break;
            }
            sleep(Duration::from_millis(40)).await;
        }
        ipc.command(json!(["set_property", "pause", false])).await?;
        loop {
            if ipc.command(json!(["get_property", "core-idle"])).await? == false
                && !ipc.paused().await?
            {
                return Ok(());
            }
            sleep(Duration::from_millis(40)).await;
        }
    }

    pub async fn play(&self, url: &str) -> Result<Playback> {
        let session = &self.session;
        let _guard = session.lock()?;
        if let Some(state) = session.live_state()? {
            let connection = timeout(Duration::from_secs(1), session.verified(&state)).await;
            if let Ok(Ok(mut ipc)) = connection {
                let result = timeout(CONFIRM, async {
                    let start = Instant::now();
                    ipc.replace(url).await?;
                    Self::ready(&mut ipc, url).await?;
                    Ok::<_, anyhow::Error>(Playback {
                        reused: true,
                        launch_ms: 0,
                        confirm_ms: start.elapsed().as_millis(),
                    })
                })
                .await
                .context(
                    "mpv replacement confirmation timed out; previous track may have stopped",
                )?;
                return result.context("managed player is alive but replacement failed; inspect its PID before retrying");
            }
            platform::retire(state.pid, &state.birth, &state.executable)
                .context("cannot safely recover stale IPC; inspect the recorded process")?;
            session.clear(&state)?;
        }
        check_version(&self.executable).await?;
        let token = format!("{:032x}", rand::random::<u128>());
        let endpoint = platform::endpoint(&session.dir, &token);
        #[cfg(unix)]
        if endpoint.len() > 100 {
            bail!("runtime socket path too long; use a shorter XDG_RUNTIME_DIR");
        }
        let mut args: Vec<String> = [
            "--no-config",
            "--player-operation-mode=cplayer",
            "--vid=no",
            "--force-window=no",
            "--terminal=no",
            "--input-terminal=no",
            "--osc=no",
            "--osd-level=0",
            "--load-scripts=no",
            "--ytdl=no",
            "--autoload-files=no",
            "--resume-playback=no",
            "--access-references=no",
            "--load-unsafe-playlists=no",
            "--idle=no",
            "--keep-open=no",
            "--loop-file=no",
            "--loop-playlist=no",
            "--cache-on-disk=no",
            "--pause=no",
            "--network-timeout=10",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        args.extend([
            format!("--input-ipc-server={endpoint}"),
            "--".into(),
            url.into(),
        ]);
        let start = Instant::now();
        let mut child = platform::spawn(&self.executable, &args)?;
        let launch_ms = start.elapsed().as_millis();
        let result = async {
            let state = State {
                pid: child.id(),
                birth: platform::birth(child.id())?,
                token,
                executable: std::fs::canonicalize(&self.executable)?,
            };
            std::fs::write(session.dir.join("player.json"), serde_json::to_vec(&state)?)?;
            let confirm = Instant::now();
            let confirmed = timeout(CONFIRM, async {
                loop {
                    if child.try_wait()?.is_some() {
                        bail!("mpv exited before loading audio");
                    }
                    if let Ok(mut ipc) = session.verified(&state).await {
                        Self::ready(&mut ipc, url).await?;
                        return Ok::<_, anyhow::Error>(());
                    }
                    sleep(Duration::from_millis(40)).await;
                }
            })
            .await
            .context("mpv loading confirmation timed out")?;
            if let Err(e) = confirmed {
                session.clear(&state)?;
                return Err(e);
            }
            Ok(Playback {
                reused: false,
                launch_ms,
                confirm_ms: confirm.elapsed().as_millis(),
            })
        }
        .await;
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            if let Ok(Some(state)) = session.read_state() {
                let _ = session.clear(&state);
            }
        }
        result
    }
}
