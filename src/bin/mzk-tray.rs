#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    mzk::tray::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("mzk-tray requires Windows. Use the mzk CLI on this platform.");
    std::process::exit(1);
}
