mod machine;
use anyhow::{Context, Result};
use clap::Parser;
use mzk::{
    catalog::{self, PAGE_SIZE, Song, Source},
    cli::{Cli, Command, Folders},
    folders, plain,
    player::{self, Status},
    provider::Browse,
};
use std::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let cli = Cli::parse();
    if let Err(error) = run(cli).await {
        eprintln!("mzk: {error:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    let began = Instant::now();
    let (song, requests, search_ms) = match cli.command {
        Command::MachineV1 { request } => {
            machine::run(&request).await;
            return Ok(());
        }
        Command::P { text } => {
            let provider = catalog::jamendo()?;
            player::executable()?;
            let search = Instant::now();
            let retry = std::env::var("MZK_JAMENDO_RETRY").as_deref() == Ok("1");
            let (track, requests) = provider
                .select_with_retry(&text, &mut rand::rng(), retry)
                .await?;
            (Song::Jamendo(track), requests, search.elapsed().as_millis())
        }
        Command::Library { action } => {
            return match action {
                Folders::Add { folder } => folders::add(&folder),
                Folders::Remove { folder } => folders::remove(&folder),
                Folders::List => {
                    for path in folders::list()? {
                        println!("{}", plain(&path.to_string_lossy()));
                    }
                    Ok(())
                }
            };
        }
        Command::Local {
            text,
            play,
            shuffle,
            page,
        } => {
            let text = text.unwrap_or_default();
            if !shuffle && play.is_none() {
                return list(Source::Local, &text, page.unwrap_or(1)).await;
            }
            let song = catalog::pick_local(&text, play)?;
            (song, 0, began.elapsed().as_millis())
        }
        Command::Search { text, page } => return list(Source::Search, &text, page).await,
        Command::Discover { tag, page } => {
            return match tag {
                Some(tag) => list(Source::Tag, &tag, page).await,
                None => list(Source::Popular, "", page).await,
            };
        }
        Command::Track { id } => {
            let provider = catalog::jamendo()?;
            player::executable()?;
            let track = provider
                .browse(Browse::Id(&id), 1)
                .await?
                .pop()
                .context("no eligible Jamendo track with this ID")?;
            (Song::Jamendo(track), 1, began.elapsed().as_millis())
        }
        Command::Player { action } => {
            println!(
                "{}",
                match player::control(action).await? {
                    Status::Playing => "playing",
                    Status::Paused => "paused",
                    Status::Stopped => "stopped",
                }
            );
            return Ok(());
        }
        #[cfg(windows)]
        Command::Tray { foreground } => {
            if foreground {
                return mzk::tray::run();
            }
            return player::platform::launch_tray();
        }
    };
    let playback = song.play().await?;
    println!("playing {}", song.credit());
    if std::env::var("MZK_DIAGNOSTICS").as_deref() == Ok("1") {
        eprintln!(
            "search_ms={search_ms} resolve_ms=0 launch_ms={} confirm_ms={} time_to_playing_ms={} api_requests={requests} reused={}",
            playback.launch_ms,
            playback.confirm_ms,
            began.elapsed().as_millis(),
            playback.reused
        );
    }
    Ok(())
}

async fn list(source: Source, text: &str, page: u16) -> Result<()> {
    let result = source.page(text, page).await?;
    if result.skipped > 0 {
        eprintln!(
            "skipped {} unavailable or unsupported entries",
            result.skipped
        );
    }
    if result.songs.is_empty() {
        if source == Source::Local {
            println!("No local matches on this page. Add music with 'mzk library add <folder>'.");
        } else {
            println!("No eligible Jamendo tracks on this page.");
        }
    }
    for (i, song) in result.songs.iter().enumerate() {
        match song {
            Song::Local(track) => {
                let number = usize::from(page - 1) * PAGE_SIZE + i + 1;
                println!("{number}\t{}\t{}", track.label(), track.album);
            }
            Song::Jamendo(track) => println!("{}\t{}", track.id, track.credit()),
        }
    }
    Ok(())
}
