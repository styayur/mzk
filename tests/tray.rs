#![cfg(all(windows, feature = "test-support"))]
//! Opt-in desktop test. Uses an isolated profile and a synthetic IPC peer.
use std::{
    path::Path,
    process::{Child, Command},
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
    core::w,
};

fn isolated(exe: &str, root: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env_remove("JAMENDO_CLIENT_ID")
        .env("LOCALAPPDATA", root)
        .env("MZK_MPV", env!("CARGO_BIN_EXE_mzk-test-player"));
    cmd
}

struct TestTray(Child);

impl Drop for TestTray {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for(message: &str, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(8), "{message}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn window() -> HWND {
    unsafe { FindWindowW(w!("mzk.TrayWindow"), null()) }
}

#[test]
#[ignore = "requires an interactive Windows desktop with Explorer and no mzk tray running"]
fn tray_shares_playback_with_cli_and_reopens() {
    assert!(
        window().is_null(),
        "close the existing mzk tray before testing"
    );
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let music = root.join("歌 单");
    std::fs::create_dir(&music).unwrap();
    std::fs::write(music.join("示例 - A.wav"), []).unwrap();
    std::fs::write(music.join("示例 - B.wav"), []).unwrap();
    let cli = || isolated(env!("CARGO_BIN_EXE_mzk"), root);
    assert!(
        cli()
            .args(["library", "add"])
            .arg(&music)
            .status()
            .unwrap()
            .success()
    );
    let mut tray = TestTray(
        isolated(env!("CARGO_BIN_EXE_mzk-tray"), root)
            .spawn()
            .unwrap(),
    );
    wait_for("tray window did not open", || !window().is_null());
    let hwnd = window();
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    assert_eq!(pid, tray.0.id());
    let send = |msg, wp, lp| unsafe { assert_ne!(PostMessageW(hwnd, msg, wp, lp), 0) };
    let now = || unsafe {
        let mut text = [0u16; 128];
        let len = SendDlgItemMessageW(hwnd, 20, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize);
        String::from_utf16_lossy(&text[..len as usize])
    };
    wait_for("tray did not list both files", || unsafe {
        SendDlgItemMessageW(hwnd, 26, LB_GETCOUNT, 0, 0) == 2
    });
    send(WM_CLOSE, 0, 0);
    wait_for("close did not hide window", || unsafe {
        IsWindowVisible(hwnd) == 0
    });
    assert!(
        cli()
            .args(["tray", "--foreground"])
            .status()
            .unwrap()
            .success()
    );
    wait_for("second launch did not reopen original window", || unsafe {
        IsWindowVisible(hwnd) != 0
    });
    send(WM_COMMAND, 31, 0);
    wait_for("first track failed", || now().contains("示例 — A"));
    let state = root.join("mzk/player.json");
    let first = std::fs::read(&state).unwrap();
    let pause = cli().args(["player", "pause"]).output().unwrap();
    assert!(
        pause.status.success(),
        "pause failed: {}",
        String::from_utf8_lossy(&pause.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&pause.stdout).trim(), "paused");
    send(WM_COMMAND, 33, 0);
    wait_for("next track failed", || now().contains("示例 — B"));
    assert_eq!(std::fs::read(&state).unwrap(), first);
    send(WM_COMMAND, 35, 0);
    wait_for("tray failed to stop player", || !state.exists());
    send(WM_APP + 2, 12, 0);
    wait_for("tray did not exit", || tray.0.try_wait().unwrap().is_some());
    assert!(tray.0.wait().unwrap().success());
}
