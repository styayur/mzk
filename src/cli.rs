use clap::{Parser, Subcommand};
use std::{num::NonZeroUsize, path::PathBuf};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Parser, Debug)]
#[command(
    version,
    about = "Browse local music and Jamendo, and control one shared mpv player"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Machine protocol v1, one JSON request and one JSON response
    MachineV1 { request: String },
    /// Find and play a song; text is treated literally, without intent analysis
    P {
        #[arg(value_parser = validate_text, allow_hyphen_values = true)]
        text: String,
    },
    /// Manage the local music folders shared with the tray
    Library {
        #[command(subcommand)]
        action: Folders,
    },
    /// List local matches, play by result number, or shuffle one song (offline)
    Local {
        #[arg(value_parser = validate_text)]
        text: Option<String>,
        /// Play a numbered match from the same search, starting at 1
        #[arg(long, conflicts_with_all = ["shuffle", "page"])]
        play: Option<NonZeroUsize>,
        /// Pick one song from all matching files
        #[arg(long, conflicts_with = "page")]
        shuffle: bool,
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=2500))]
        page: Option<u16>,
    },
    /// List Jamendo results with IDs and attribution
    Search {
        #[arg(value_parser = validate_text)]
        text: String,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..=1000))]
        page: u16,
    },
    /// Browse Jamendo weekly favorites or a genre such as jazz
    Discover {
        #[arg(value_parser = validate_text)]
        tag: Option<String>,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..=1000))]
        page: u16,
    },
    /// Play a Jamendo track by its numeric ID
    Track {
        #[arg(value_parser = parse_id)]
        id: String,
    },
    /// Control the managed player without a new search
    Player {
        #[arg(value_enum)]
        action: crate::player::Control,
    },
    /// Open the Windows notification area player
    #[cfg(windows)]
    Tray {
        /// Keep the tray attached to this terminal
        #[arg(long)]
        foreground: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum Folders {
    /// Register a music folder and its subfolders
    Add { folder: PathBuf },
    /// Unregister a folder without deleting any files
    Remove { folder: PathBuf },
    /// List registered music folders
    List,
}

fn parse_id(id: &str) -> Result<String, String> {
    if crate::provider::valid_id(id) {
        Ok(id.into())
    } else {
        Err("expected a Jamendo track ID (1–20 digits)".into())
    }
}

pub fn validate_text(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("text must not be empty".into());
    }
    if text.len() > 4096 || text.graphemes(true).count() > 256 {
        return Err("text must be at most 256 graphemes and 4096 UTF-8 bytes".into());
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_unicode_and_invalid_arguments() {
        for text in [
            "Clair de lune",
            "我希望明天是晴天",
            "é日本語",
            "123",
            "x != y; --stop",
            "--flag",
        ] {
            let cli = Cli::try_parse_from(["mzk", "p", text]).unwrap();
            let Command::P { text: actual } = cli.command else {
                panic!("expected p");
            };
            assert_eq!(actual, text);
        }
        for args in [
            vec!["mzk"],
            vec!["mzk", "c"],
            vec!["mzk", "stop"],
            vec!["mzk", "p"],
            vec!["mzk", "p", ""],
            vec!["mzk", "p", "  "],
            vec!["mzk", "p", "a", "b"],
            vec!["mzk", "--unknown"],
            vec!["mzk", "player", "quit"],
            vec!["mzk", "search", ""],
            vec!["mzk", "discover", "--page", "1001"],
            vec!["mzk", "local", "--page", "0"],
            vec!["mzk", "local", "--play", "0"],
            vec!["mzk", "local", "--play", "1", "--shuffle"],
            vec!["mzk", "track", "https://example.org/"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        assert!(Cli::try_parse_from(["mzk", "p", &"中".repeat(257)]).is_err());
        assert!(validate_text(&format!("x{}", "\u{301}".repeat(4096))).is_err());
    }
}
