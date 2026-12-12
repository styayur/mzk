#![cfg(feature = "test-support")]
use mzk::player::{Control, Player, Status, platform};
use std::{
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

fn timed_launcher(dir: &Path, url: &str) -> (Output, Duration) {
    let fake = env!("CARGO_BIN_EXE_mzk-test-player");
    let start = Instant::now();
    let child = Command::new(fake)
        .args(["--launch", fake, dir.to_str().unwrap(), url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let spawn = start.elapsed();
    (child.wait_with_output().unwrap(), spawn)
}

fn launcher(dir: &Path, url: &str) -> Output {
    timed_launcher(dir, url).0
}

#[tokio::test]
async fn controls_share_one_player_and_confirm_state_changes() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("run");
    let player = Player::isolated("nonexistent".into(), dir.clone());
    let session = player.session();
    assert_eq!(
        session.control(Control::Status).await.unwrap(),
        Status::Stopped
    );
    assert_eq!(session.snapshot().await.unwrap(), (Status::Stopped, None));
    assert!(session.control(Control::Pause).await.is_err());
    assert!(!dir.join("player.json").exists());

    let path = r"\\?\C:\我的音乐\Café & 月光 (live).flac";
    let first = launcher(&dir, path);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let journal = std::fs::read(dir.join("player.json")).unwrap();
    // A real endpoint for a different PID must never receive a quit command.
    let mut conflict = serde_json::from_slice::<serde_json::Value>(&journal).unwrap();
    let pid = conflict["pid"].as_u64().unwrap() as u32;
    conflict["pid"] = std::process::id().into();
    conflict["birth"] = platform::birth(std::process::id()).unwrap().into();
    std::fs::write(dir.join("player.json"), conflict.to_string()).unwrap();
    assert!(session.control(Control::Stop).await.is_err());
    assert!(platform::birth(pid).is_ok());
    std::fs::write(dir.join("player.json"), &journal).unwrap();
    assert_eq!(
        session.snapshot().await.unwrap(),
        (Status::Playing, Some(path.into()))
    );
    for (action, expected) in [
        (Control::Status, Status::Playing),
        (Control::Pause, Status::Paused),
        (Control::Pause, Status::Paused),
        (Control::Status, Status::Paused),
        (Control::Resume, Status::Playing),
        (Control::Toggle, Status::Paused),
        (Control::Toggle, Status::Playing),
        (Control::Pause, Status::Paused),
    ] {
        assert_eq!(session.control(action).await.unwrap(), expected);
    }
    assert_eq!(
        session.snapshot().await.unwrap(),
        (Status::Paused, Some(path.into()))
    );

    // A replacement unpauses. Even a successful set_property reply alone is insufficient.
    assert!(player.play("second").await.unwrap().reused);
    assert_eq!(
        session.control(Control::Status).await.unwrap(),
        Status::Playing
    );
    assert_eq!(
        session.snapshot().await.unwrap(),
        (Status::Playing, Some("second".into()))
    );
    assert!(player.play("ignore-pause").await.unwrap().reused);
    assert!(session.control(Control::Pause).await.is_err());
    assert_eq!(std::fs::read(dir.join("player.json")).unwrap(), journal);
    assert_eq!(
        session.control(Control::Stop).await.unwrap(),
        Status::Stopped
    );
    assert!(platform::birth(pid).is_err());
    assert!(!dir.join("player.json").exists());
    assert_eq!(
        session.control(Control::Stop).await.unwrap(),
        Status::Stopped
    );
}

#[tokio::test]
async fn detached_mock_survives_launcher_switches_and_expires() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("run");
    let start = Instant::now();
    let (first, spawn) = timed_launcher(&dir, "first");
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    // Include process creation in the deadline, even on the first run of a new binary.
    let wall = start.elapsed();
    eprintln!(
        "mock first elapsed_ms={} launcher_spawn_ms={} {}",
        wall.as_millis(),
        spawn.as_millis(),
        String::from_utf8_lossy(&first.stdout)
    );
    assert!(
        wall < Duration::from_secs(3),
        "launcher did not return within the player's lifetime"
    );
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("player.json")).unwrap()).unwrap();
    let pid = state["pid"].as_u64().unwrap() as u32;
    let birth = state["birth"].as_str().unwrap();
    assert_eq!(platform::birth(pid).unwrap(), birth);
    #[cfg(unix)]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        let (_, fields) = stat.rsplit_once(')').unwrap();
        assert_eq!(
            fields
                .split_whitespace()
                .nth(3)
                .unwrap()
                .parse::<u32>()
                .unwrap(),
            pid
        );
    }
    let second = launcher(&dir, "second");
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(String::from_utf8_lossy(&second.stdout).contains("reused=true"));
    let failed = launcher(&dir, "fail");
    assert!(!failed.status.success());
    assert!(!String::from_utf8_lossy(&failed.stdout).contains("playing"));
    tokio::time::sleep(Duration::from_secs(4)).await;
    // On Unix an unreaped adopted child can remain a zombie; birth() excludes it.
    assert!(platform::birth(pid).is_err());
    let fresh = launcher(&dir, "new");
    assert!(
        fresh.status.success(),
        "{}",
        String::from_utf8_lossy(&fresh.stderr)
    );
    assert!(String::from_utf8_lossy(&fresh.stdout).contains("reused=false"));
    tokio::time::sleep(Duration::from_secs(4)).await;
}

#[tokio::test]
async fn stale_state_never_controls_an_unrelated_process() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("run");
    platform::secure_dir(&dir).unwrap();
    let pid = std::process::id();
    let state = serde_json::json!({"pid":pid, "birth":platform::birth(pid).unwrap(), "token":"0123456789abcdef0123456789abcdef", "executable":env!("CARGO_BIN_EXE_mzk-test-player")});
    std::fs::write(dir.join("player.json"), state.to_string()).unwrap();
    let p = Player::isolated("nonexistent".into(), dir.clone());
    assert!(p.session().control(Control::Stop).await.is_err());
    assert!(p.session().snapshot().await.is_err());
    assert!(dir.join("player.json").exists());
    assert!(p.play("first").await.is_err());
    assert!(platform::birth(pid).is_ok());
    // A stale PID generation may be discarded, without terminating that PID.
    let state = serde_json::json!({"pid":pid, "birth":"obsolete", "token":"0123456789abcdef0123456789abcdef", "executable":env!("CARGO_BIN_EXE_mzk-test-player")});
    std::fs::write(dir.join("player.json"), state.to_string()).unwrap();
    assert_eq!(
        p.session().control(Control::Stop).await.unwrap(),
        Status::Stopped
    );
    assert!(!dir.join("player.json").exists());
    std::fs::write(dir.join("player.json"), state.to_string()).unwrap();
    assert!(p.play("first").await.is_err());
    assert!(!dir.join("player.json").exists());
    assert!(platform::birth(pid).is_ok());
}

#[tokio::test]
async fn live_stale_endpoint_retires_only_verified_owned_generation() {
    for _ in 0..5 {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("run");
        platform::secure_dir(&dir).unwrap();
        let exe = env!("CARGO_BIN_EXE_mzk-test-player");
        let ready = temp.path().join("orphan-ready");
        let mut orphan = Command::new(exe)
            .arg("--orphan")
            .arg(&ready)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // Model a previously launched player, not a child still traversing exec.
        tokio::time::timeout(Duration::from_secs(3), async {
            while !ready.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let pid = orphan.id();
        let state = serde_json::json!({"pid":pid, "birth":platform::birth(pid).unwrap(), "token":"0123456789abcdef0123456789abcdef", "executable":std::fs::canonicalize(exe).unwrap()});
        std::fs::write(dir.join("player.json"), state.to_string()).unwrap();
        let player = Player::isolated(exe.into(), dir.clone());
        // Unlike replacement, a control request never retires a live stale endpoint.
        assert!(player.session().control(Control::Stop).await.is_err());
        assert!(orphan.try_wait().unwrap().is_none());
        let result = player.play("replacement").await.unwrap();
        assert!(!result.reused);
        assert!(orphan.try_wait().unwrap().is_some());
        let next: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("player.json")).unwrap()).unwrap();
        assert_ne!(next["pid"].as_u64().unwrap(), pid as u64);
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
}

#[tokio::test]
async fn concurrent_and_corrupt_state_fail_without_a_second_player() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("run");
    platform::secure_dir(&dir).unwrap();
    let guard = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("launch.lock"))
        .unwrap();
    guard.lock().unwrap();
    let player = Player::isolated("nonexistent".into(), dir.clone());
    assert!(player.session().control(Control::Toggle).await.is_err());
    assert!(
        player
            .play("test")
            .await
            .unwrap_err()
            .to_string()
            .contains("another mzk")
    );
    drop(guard);
    std::fs::write(dir.join("player.json"), "corrupt").unwrap();
    assert!(player.session().control(Control::Stop).await.is_err());
    assert!(player.play("test").await.is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join("player.json")).unwrap(),
        "corrupt"
    );
}
