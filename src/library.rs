//! In-memory catalog of user-selected folders. No audio files are opened during a scan.
use crate::{matching::normalize, plain};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, Metadata},
    path::{Component, Path, PathBuf},
};

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug)]
pub struct LocalTrack {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Debug, Default)]
pub struct Library {
    pub tracks: Vec<LocalTrack>,
    pub skipped: usize,
}

fn supported(path: &Path) -> bool {
    const AUDIO: &[&str] = &[
        "aac", "aif", "aiff", "alac", "ape", "dff", "dsf", "flac", "m4a", "m4b", "mka", "mp2",
        "mp3", "mpc", "oga", "ogg", "opus", "wav", "wave", "wma", "wv",
    ];
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| AUDIO.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(unix)]
    {
        meta.is_symlink()
    }
}

// Check ancestors before descending. Canonicalizing first would hide a link.
fn checked_metadata(path: &Path) -> Result<Metadata> {
    ensure!(
        path.is_absolute() && path.to_str().is_some(),
        "expected an absolute Unicode music path"
    );
    #[cfg(windows)]
    {
        use std::path::Prefix;
        ensure!(
            matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))),
            "choose a local drive instead of a network or device path"
        );
    }
    let mut part = PathBuf::new();
    let mut metadata = None;
    for component in path.components() {
        ensure!(
            component != Component::ParentDir,
            "music paths cannot contain '..'"
        );
        part.push(component);
        // A verbatim drive prefix (\\?\C:) alone counts as absolute on
        // Windows. Wait for the root separator before querying its metadata.
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        let meta = fs::symlink_metadata(&part).context("music path is unavailable")?;
        ensure!(
            !linked(&meta),
            "music paths cannot contain links or reparse points"
        );
        metadata = Some(meta);
    }
    metadata.context("missing music path")
}

pub fn validate_root(root: &Path) -> Result<()> {
    ensure!(checked_metadata(root)?.is_dir(), "select a music folder");
    fs::read_dir(root).context("cannot read music folder")?;
    Ok(())
}

pub fn scan(roots: &[PathBuf]) -> Result<Library> {
    let mut library = Library::default();
    let mut folders = Vec::new();
    for root in roots {
        match validate_root(root).and_then(|()| Ok(fs::canonicalize(root)?)) {
            Ok(folder) => folders.push(folder),
            Err(_) => library.skipped += 1,
        }
    }
    ensure!(
        roots.is_empty() || !folders.is_empty(),
        "no readable music folders"
    );
    // Parent roots sort first, so overlapping selections yield the same layout
    // and labels regardless of the order in which folders were added.
    folders.sort();
    folders.dedup_by(|folder, previous| folder.starts_with(previous));
    let mut remaining = MAX_ENTRIES;
    for root in &folders {
        library.visit(root, root, 0, &mut remaining)?;
    }
    library.tracks.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(library)
}

impl Library {
    fn visit(
        &mut self,
        root: &Path,
        folder: &Path,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<()> {
        let Ok(entries) = fs::read_dir(folder) else {
            self.skipped += 1;
            return Ok(());
        };
        for entry in entries {
            *remaining = remaining
                .checked_sub(1)
                .context("select smaller music folders to stay within 100,000 entries")?;
            let Ok((path, meta)) = entry.and_then(|e| Ok((e.path(), e.metadata()?))) else {
                self.skipped += 1;
                continue;
            };
            if linked(&meta) || path.to_str().is_none() || (meta.is_dir() && depth >= MAX_DEPTH) {
                self.skipped += 1;
            } else if meta.is_dir() {
                self.visit(root, &path, depth + 1, remaining)?;
            } else if meta.is_file() && supported(&path) {
                if let Some(track) = LocalTrack::from_path(root, &path) {
                    self.tracks.push(track);
                } else {
                    self.skipped += 1;
                }
            }
        }
        Ok(())
    }

    /// Linear scan with stable path order within each rank. Blank text browses all.
    pub fn search(&self, text: &str) -> Vec<&LocalTrack> {
        let query = normalize(text);
        if query.trim().is_empty() {
            return self.tracks.iter().collect();
        }
        let mut ranks: [Vec<_>; 4] = Default::default();
        for track in &self.tracks {
            let title = normalize(&track.title);
            let artist = normalize(&track.artist);
            let album = normalize(&track.album);
            let stem = normalize(
                track
                    .path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default(),
            );
            let combined = format!("{artist} {title}");
            let by_label = query
                .strip_prefix(&artist)
                .and_then(|s| s.strip_prefix(" — "));
            let rank =
                if title == query || stem == query || combined == query || by_label == Some(&title)
                {
                    0
                } else if artist == query || album == query {
                    1
                } else if title.contains(&query) {
                    2
                } else if [&combined, &album, &stem]
                    .iter()
                    .any(|s| s.contains(&query))
                {
                    3
                } else {
                    continue;
                };
            ranks[rank].push(track);
        }
        ranks.into_iter().flatten().collect()
    }
}

fn without_number(stem: &str) -> &str {
    let rest = stem.trim_start_matches(|c: char| c.is_ascii_digit());
    let title = rest.trim_start_matches([' ', '.', '-', '_', ')']);
    if (1..=3).contains(&(stem.len() - rest.len())) && title != rest && !title.is_empty() {
        title
    } else {
        stem
    }
}

impl LocalTrack {
    fn from_path(root: &Path, path: &Path) -> Option<Self> {
        let stem = plain(path.file_stem()?.to_str()?);
        let name = without_number(stem.trim());
        let folder = path.strip_prefix(root).ok()?.parent()?;
        let parent = folder
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let grandparent = folder
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str());
        let (artist, title, album) = match [" - ", " — ", " – "]
            .iter()
            .find_map(|sep| name.split_once(sep))
        {
            Some((artist, title)) => (artist, title, parent),
            None => match grandparent {
                Some(artist) => (artist, name, parent),
                None => (parent, name, ""),
            },
        };
        (!title.trim().is_empty()).then(|| Self {
            path: path.to_owned(),
            title: title.trim().to_owned(),
            artist: plain(artist.trim()),
            album: plain(album.trim()),
        })
    }

    pub fn label(&self) -> String {
        if self.artist.is_empty() {
            plain(&self.title)
        } else {
            plain(&format!("{} — {}", self.artist, self.title))
        }
    }

    pub fn play_path(&self) -> Result<&str> {
        ensure!(
            supported(&self.path) && checked_metadata(&self.path)?.is_file(),
            "local audio file is no longer available"
        );
        self.path.to_str().context("audio path must be Unicode")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(root: &Path, name: &str) -> PathBuf {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, []).unwrap();
        path
    }

    #[test]
    fn recursive_scan_deduplicates_and_derives_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let song = fixture(root, "画家/月光/02. 暮色.FlAc");
        fixture(root, "画家/月光/01 - Guest - 天空.mp3");
        fixture(root, "1979.OPUS");
        fixture(root, "画家/2Pac — Unplugged.ogg");
        for name in [
            "cover.jpg",
            "song.mp3.exe",
            "playlist.m3u",
            "station.pls",
            "mix.m3u8",
        ] {
            fixture(root, name);
        }
        let library = scan(&[root.join("画家"), root.to_owned(), root.to_owned()]).unwrap();
        assert_eq!(library.skipped, 0);
        assert_eq!(library.search("").len(), 4);
        let songs = library.search("月光");
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].label(), "Guest — 天空");
        assert_eq!(songs[1].label(), "画家 — 暮色");
        assert_eq!(
            Path::new(songs[1].play_path().unwrap()),
            fs::canonicalize(song).unwrap()
        );
        assert_eq!(library.search("1979")[0].label(), "1979");
        assert_eq!(library.search("2pac")[0].title, "Unplugged");
    }

    #[test]
    fn normalized_literal_search_prefers_exact_results() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fixture(root, "A - Café live.wav");
        fixture(root, "Café - Day.m4a");
        fixture(root, "Z/Album/03 Cafe\u{301}.aac");
        let library = scan(&[root.to_owned()]).unwrap();
        let songs = library.search("ＣＡＦÉ");
        assert_eq!(songs.len(), 3);
        assert_eq!(songs[0].artist, "Z");
        assert_eq!(songs[1].title, "Day");
        assert_eq!(songs[2].artist, "A");
        for query in ["03 café", "z café", "Z — Café", "ALBU"] {
            assert_eq!(library.search(query)[0].artist, "Z");
        }
        assert_eq!(library.search("afe\u{301}").len(), 3);
        assert!(library.search(".*").is_empty());
        assert_eq!(plain("\x1bA\n\u{202e}B\u{2067}🌕"), "AB🌕");
    }

    #[test]
    fn missing_roots_limits_and_playback_revalidation() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let song = fixture(root, "空 白.wav");
        assert!(validate_root(&song).is_err());
        assert!(validate_root(Path::new(".")).is_err());
        assert!(scan(&[root.join("missing")]).is_err());
        assert!(scan(&[]).unwrap().tracks.is_empty());
        let mut library = scan(&[root.to_owned(), root.join("missing")]).unwrap();
        assert_eq!(library.skipped, 1);
        assert!(library.visit(root, root, 0, &mut 0).is_err());
        let mut track = library.tracks.pop().unwrap();
        fs::remove_file(&song).unwrap();
        assert!(track.play_path().is_err());
        fs::create_dir(&song).unwrap();
        assert!(track.play_path().is_err());
        track.path = fixture(root, "mix.m3u");
        assert!(track.play_path().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn skips_links_and_rejects_replaced_ancestors() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fixture(root, "artist/track.mp3");
        symlink(root, root.join("loop")).unwrap();
        symlink(root.join("artist/track.mp3"), root.join("other.wav")).unwrap();
        assert!(validate_root(&root.join("loop/artist")).is_err());
        let library = scan(&[root.to_owned()]).unwrap();
        assert_eq!(library.tracks.len(), 1);
        assert_eq!(library.skipped, 2);
        fs::rename(root.join("artist"), root.join("old")).unwrap();
        symlink(root.join("old"), root.join("artist")).unwrap();
        assert!(library.tracks[0].play_path().is_err());
    }
}
