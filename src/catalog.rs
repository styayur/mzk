//! Shared search results and playback for the CLI and the Windows tray.
use crate::{
    cli::validate_text,
    folders,
    library::{self, Library, LocalTrack},
    player::{self, Playback, Player},
    provider::{Browse, Jamendo, Track},
};
use anyhow::{Context, Result, ensure};

pub use crate::provider::PAGE_SIZE;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Local,
    Search,
    Popular,
    Tag,
}

#[derive(Clone, Debug)]
pub enum Song {
    Local(LocalTrack),
    Jamendo(Track),
}

impl Song {
    #[cfg(windows)]
    pub(crate) fn same_track(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Local(a), Self::Local(b)) => a.path == b.path,
            (Self::Jamendo(a), Self::Jamendo(b)) => a.id == b.id,
            _ => false,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Local(track) => track.label(),
            Self::Jamendo(track) => track.label(),
        }
    }

    pub fn credit(&self) -> String {
        match self {
            Self::Local(track) => track.label(),
            Self::Jamendo(track) => track.credit(),
        }
    }

    pub fn matches_path(&self, path: &str) -> bool {
        match self {
            Self::Local(t) => t
                .path
                .to_str()
                .is_some_and(|expected| player::same_source(expected, path)),
            Self::Jamendo(t) => t.audio == path,
        }
    }

    pub async fn play(&self) -> Result<Playback> {
        let path = match self {
            Self::Local(track) => track.play_path()?,
            Self::Jamendo(track) => {
                ensure!(track.eligible(), "invalid Jamendo track");
                &track.audio
            }
        };
        Player::new(player::executable()?)?.play(path).await
    }
}

pub fn jamendo() -> Result<Jamendo> {
    Jamendo::new(std::env::var("JAMENDO_CLIENT_ID").context(
        "set JAMENDO_CLIENT_ID to your application's client ID from https://devportal.jamendo.com/",
    )?)
}

fn local() -> Result<Library> {
    library::scan(&folders::list()?)
}

pub fn pick_local(text: &str, number: Option<std::num::NonZeroUsize>) -> Result<Song> {
    let library = local()?;
    let matches = library.search(text);
    ensure!(
        !matches.is_empty(),
        "no local matches; add a folder with 'mzk library add <folder>'"
    );
    let index = number.map_or_else(|| rand::random_range(0..matches.len()), |n| n.get() - 1);
    let track = matches
        .get(index)
        .context("local result number out of range")?;
    Ok(Song::Local((*track).clone()))
}

#[derive(Default)]
pub struct Page {
    pub songs: Vec<Song>,
    /// Only a local scan knows the complete count.
    pub total: Option<usize>,
    pub skipped: usize,
}

impl Source {
    pub async fn page(self, text: &str, page: u16) -> Result<Page> {
        if self == Self::Local {
            ensure!((1..=2500).contains(&page), "invalid local page");
            if !text.is_empty() {
                validate_text(text).map_err(anyhow::Error::msg)?;
            }
            let library = local()?;
            let matches = library.search(text);
            let total = matches.len();
            let songs = matches
                .into_iter()
                .skip(usize::from(page - 1) * PAGE_SIZE)
                .take(PAGE_SIZE)
                .cloned()
                .map(Song::Local)
                .collect();
            return Ok(Page {
                songs,
                total: Some(total),
                skipped: library.skipped,
            });
        }
        let mode = match self {
            Self::Search => Browse::Search(text),
            Self::Popular => Browse::Popular,
            Self::Tag => Browse::Tag(text),
            Self::Local => unreachable!(),
        };
        let tracks = jamendo()?.browse(mode, page).await?;
        Ok(Page {
            songs: tracks.into_iter().map(Song::Jamendo).collect(),
            ..Page::default()
        })
    }
}
