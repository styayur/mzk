//! Preferences contain only folders explicitly added by the user.
use crate::{library, player::platform};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 64 * 1024;
const MAX_FOLDERS: usize = 64;

fn directory() -> Result<PathBuf> {
    #[cfg(windows)]
    {
        platform::runtime_path()
    }
    #[cfg(unix)]
    {
        let parent = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .context("set XDG_CONFIG_HOME or HOME for the music library")?;
        ensure!(parent.is_absolute(), "config parent must be absolute");
        Ok(parent.join("mzk"))
    }
}

fn read(dir: &Path) -> Result<Vec<PathBuf>> {
    let path = dir.join("library.json");
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    platform::secure_dir(dir)?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "library.json exceeds 64 KiB"
    );
    let folders: Vec<PathBuf> = serde_json::from_slice(&bytes)
        .context("invalid library.json; inspect your music folder list")?;
    ensure!(
        folders.len() <= MAX_FOLDERS && folders.iter().all(|p| p.is_absolute()),
        "library.json must contain at most 64 absolute folder paths"
    );
    Ok(folders)
}

pub fn list() -> Result<Vec<PathBuf>> {
    read(&directory()?)
}

pub fn add(path: &Path) -> Result<()> {
    let path = std::path::absolute(path)?;
    library::validate_root(&path)?;
    update(&directory()?, &path, true)
}

pub fn remove(path: &Path) -> Result<()> {
    // A disconnected drive must still be removable.
    update(&directory()?, &std::path::absolute(path)?, false)
}

fn update(dir: &Path, path: &Path, adding: bool) -> Result<()> {
    #[cfg(unix)]
    fs::create_dir_all(dir.parent().context("missing config parent")?)?;
    platform::secure_dir(dir)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("library.lock"))?;
    lock.try_lock()
        .context("another mzk is updating music folders")?;
    let mut folders = read(dir)?;
    let existing = folders.iter().position(|p| p == path);
    // Windows users may add the same folder through ordinary and verbatim drive paths.
    #[cfg(windows)]
    let existing = existing.or_else(|| {
        library::validate_root(path).ok()?;
        let canonical = fs::canonicalize(path).ok()?;
        folders.iter().position(|p| {
            library::validate_root(p).is_ok() && fs::canonicalize(p).is_ok_and(|p| p == canonical)
        })
    });
    if adding {
        if existing.is_some() {
            return Ok(());
        }
        ensure!(folders.len() < MAX_FOLDERS, "at most 64 music folders");
        folders.push(path.to_owned());
    } else {
        let index = existing.context("folder is not registered")?;
        folders.remove(index);
    }
    let bytes = serde_json::to_vec_pretty(&folders)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "library.json exceeds 64 KiB"
    );
    let tmp = dir.join(format!("library-{:032x}.tmp", rand::random::<u128>()));
    let mut file = File::create_new(&tmp)?;
    let result = (|| {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, dir.join("library.json"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.context("could not save music folder list")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_preserve_bad_data_and_do_not_need_a_connected_drive_to_remove() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("preferences");
        let folder = temp.path().join("音乐");
        assert!(read(&dir).unwrap().is_empty());
        update(&dir, &folder, true).unwrap();
        update(&dir, &folder, true).unwrap();
        assert_eq!(read(&dir).unwrap(), std::slice::from_ref(&folder));
        update(&dir, &folder, false).unwrap();
        assert!(read(&dir).unwrap().is_empty());
        let path = dir.join("library.json");
        for invalid in ["corrupt", r#"["../relative"]"#] {
            fs::write(&path, invalid).unwrap();
            assert!(update(&dir, &folder, true).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
    }

    #[cfg(windows)]
    #[test]
    fn drive_paths_register_once() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("preferences");
        let music = temp.path().join("music");
        fs::create_dir(&music).unwrap();
        let canonical = fs::canonicalize(&music).unwrap();
        update(&dir, &music, true).unwrap();
        update(&dir, &canonical, true).unwrap();
        assert_eq!(read(&dir).unwrap().len(), 1);
        update(&dir, &canonical, false).unwrap();
        assert!(read(&dir).unwrap().is_empty());
    }
}
