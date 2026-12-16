use std::process::Command;

#[test]
fn actual_cli_help_errors_and_credentials() {
    let binary = env!("CARGO_BIN_EXE_mzk");
    let help = Command::new(binary).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("p"));
    let version = Command::new(binary).arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        concat!("mzk ", env!("CARGO_PKG_VERSION"))
    );
    for args in [vec!["c"], vec!["p", ""], vec!["stop"], vec!["p", "a", "b"]] {
        let out = Command::new(binary).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("playing"));
    }
    let out = Command::new(binary)
        .args(["p", "中文 é 123 !"])
        .env_remove("JAMENDO_CLIENT_ID")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("JAMENDO_CLIENT_ID"));
    assert!(out.stdout.is_empty());
    let out = Command::new(binary)
        .args(["p", "test"])
        .env("JAMENDO_CLIENT_ID", "secret-test-marker")
        .env_remove("MZK_MPV")
        .env("PATH", "")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("https://mpv.io/installation/"));
    assert!(!err.contains("secret-test-marker"));
    assert!(out.stdout.is_empty());
}

fn isolated(root: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mzk"));
    cmd.env_remove("JAMENDO_CLIENT_ID")
        .env("MZK_MPV", "deliberately-relative")
        .env("LOCALAPPDATA", root)
        .env("XDG_CONFIG_HOME", root)
        .env("XDG_RUNTIME_DIR", root);
    cmd
}

fn output(root: &std::path::Path, args: &[&str]) -> String {
    let result = isolated(root).args(args).output().unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn local_catalog_is_explicit_offline_and_paged() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let music = root.join("测试 music");
    std::fs::create_dir(&music).unwrap();
    for i in 1..=41 {
        std::fs::write(music.join(format!("歌手 - 夏天 {i:02}.FLAC")), []).unwrap();
    }
    let path = music.to_str().unwrap();
    assert!(output(root, &["library", "list"]).is_empty());
    assert!(!output(root, &["local"]).contains("夏天"));
    output(root, &["library", "add", path]);
    assert!(output(root, &["library", "list"]).contains("测试 music"));
    assert_eq!(output(root, &["local", "歌手"]).lines().count(), 40);
    assert!(output(root, &["local", "--page", "2"]).starts_with("41\t歌手 — 夏天 41"));
    assert!(output(root, &["local", "夏天 ０３"]).starts_with("1\t歌手 — 夏天 03"));
    let invalid = isolated(root)
        .args(["local", "--play", "42"])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("out of range"));
    assert_eq!(output(root, &["player", "status"]).trim(), "stopped");
    assert_eq!(output(root, &["player", "stop"]).trim(), "stopped");
    for args in [
        vec!["search", "jazz"],
        vec!["discover"],
        vec!["track", "12"],
    ] {
        let result = isolated(root).args(args).output().unwrap();
        assert!(String::from_utf8_lossy(&result.stderr).contains("JAMENDO_CLIENT_ID"));
        assert!(result.stdout.is_empty());
    }
    output(root, &["library", "remove", path]);
    assert!(output(root, &["library", "list"]).is_empty());
    assert_eq!(std::fs::read_dir(music).unwrap().count(), 41);
    let config = std::fs::read_to_string(root.join("mzk/library.json")).unwrap();
    assert_eq!(config, "[]");
}

#[cfg(feature = "test-support")]
#[test]
fn local_play_and_control_across_cli_invocations() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("music");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("Orchestre - Café 月.wav"), []).unwrap();
    output(root, &["library", "add", folder.to_str().unwrap()]);
    let play = isolated(root)
        .env("MZK_MPV", env!("CARGO_BIN_EXE_mzk-test-player"))
        .env("MZK_DIAGNOSTICS", "1")
        .args(["local", "café", "--play", "1"])
        .output()
        .unwrap();
    let diagnostics = String::from_utf8_lossy(&play.stderr);
    assert!(play.status.success(), "{diagnostics}");
    assert!(diagnostics.contains("api_requests=0"));
    assert!(!diagnostics.contains("Café"));
    assert_eq!(
        String::from_utf8_lossy(&play.stdout).trim(),
        "playing Orchestre — Café 月"
    );
    assert_eq!(output(root, &["player", "pause"]).trim(), "paused");
    assert_eq!(output(root, &["player", "toggle"]).trim(), "playing");
    assert_eq!(output(root, &["player", "stop"]).trim(), "stopped");
}
#[test]
fn machine_catalog_and_stale_refs() {
    use serde_json::{Value, json};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let music = root.join("钢琴");
    std::fs::create_dir(&music).unwrap();
    for i in 0..100 {
        std::fs::write(music.join(format!("春 - 月{i:03}.wav")), b"x").unwrap();
    }
    output(root, &["library", "add", music.to_str().unwrap()]);
    let ask = |req: Value| {
        let out = isolated(root)
            .args(["machine-v1", &req.to_string()])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["api"], 1);
        assert_eq!(v["ok"], out.status.success());
        assert!(!v.to_string().contains(root.to_str().unwrap()));
        v
    };
    let page = ask(json!({"op":"search","offset":90,"limit":2}));
    assert_eq!(page["result"]["total"], 100);
    let song = &page["result"]["rows"][0];
    let id = &song["id"];
    assert_eq!(song["title"], "月090");
    assert_eq!(
        &ask(json!({"op":"direct","query":"月090"}))["result"]["track"]["id"],
        id
    );
    let req = json!({"op":"sample","seed":42,"exclude":[id]});
    let first = ask(req.clone());
    assert_eq!(first["result"]["total"], 99);
    assert_eq!(first, ask(req));
    assert_ne!(&first["result"]["track"]["id"], id);
    let one = json!({"op":"sample","query":"月090","avoid":[id]});
    assert_eq!(ask(one)["result"]["relaxed"], true);
    assert_eq!(
        ask(json!({"op":"sample","without":song["artist_id"]}))["error"],
        "no_match"
    );
    std::fs::write(music.join("a.wav"), b"new").unwrap();
    assert_eq!(
        &ask(json!({"op":"direct","query":"月090"}))["result"]["track"]["id"],
        id
    );
    std::fs::write(music.join("春 - 月090.wav"), b"changed").unwrap();
    assert_eq!(ask(json!({"op":"play","id":id}))["error"], "stale");
    assert_eq!(
        ask(json!({"op":"play","id":id,"path":"bad"}))["error"],
        "invalid_request"
    );
}
