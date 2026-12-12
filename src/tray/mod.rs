//! Windows notification area entry point. The UI thread owns all native handles.
mod native;

use crate::{
    catalog::{self, Page, Song, Source},
    folders,
    player::{self, Control, Status},
};
use anyhow::{Context, Result, ensure};
use native::{Window, tr};
use std::{path::PathBuf, sync::mpsc};

pub fn run() -> Result<()> {
    native::run().inspect_err(|err| native::alert(&format!("{err:#}")))
}

// Native controls and menu commands share IDs. WM_APP messages never contain data pointers.
const OPEN: usize = 10;
const MENU: usize = 11;
const EXIT: usize = 12;
const RESTORE_ICON: usize = 13;
const READY: usize = 14;
const TICK: usize = 15;
const NOW: usize = 20;
const ADD: usize = 21;
const FOLDERS: usize = 22;
const SOURCE: usize = 23;
const QUERY: usize = 24;
const SEARCH: usize = 25;
const LIST: usize = 26;
const INFO: usize = 27;
const BACK: usize = 28;
const MORE: usize = 29;
const CREDIT: usize = 30;
const PLAY: usize = 31;
const PREV: usize = 32;
const NEXT: usize = 33;
const TOGGLE: usize = 34;
const STOP: usize = 35;
const SHUFFLE: usize = 36;
const DETAILS: usize = 37;

enum Job {
    Browse(Source, String, u16),
    Add(PathBuf),
    Remove(PathBuf),
    Play(Song),
    Shuffle,
    Control(Control),
    Snapshot,
}

enum Reply {
    Results(Page, u16, String),
    Playing(Song),
    State(Status, Option<String>),
}

async fn execute(job: Job) -> Result<Reply> {
    match job {
        Job::Browse(source, text, page) => {
            return Ok(Reply::Results(source.page(&text, page).await?, page, text));
        }
        Job::Add(path) => folders::add(&path)?,
        Job::Remove(path) => folders::remove(&path)?,
        Job::Play(_) | Job::Shuffle => {
            let song = if let Job::Play(song) = job {
                song
            } else {
                catalog::pick_local("", None)?
            };
            song.play().await?;
            return Ok(Reply::Playing(song));
        }
        Job::Control(_) | Job::Snapshot => {
            if let Job::Control(action) = job {
                player::control(action).await?;
            }
            let (status, path) = player::snapshot().await?;
            return Ok(Reply::State(status, path));
        }
    }
    Ok(Reply::Results(
        Source::Local.page("", 1).await?,
        1,
        String::new(),
    ))
}

struct Desktop {
    window: Window,
    results: Page,
    page: u16,
    submitted: Option<String>,
    playing: Option<Song>,
    status: Status,
}

fn neighbor(len: usize, current: Option<usize>, forward: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (current, forward) {
        (None, true) => 0,
        (None, false) => len - 1,
        (Some(i), true) => (i + 1) % len,
        (Some(i), false) => (i + len - 1) % len,
    })
}

impl Desktop {
    fn set_busy(&self, busy: bool) {
        let w = &self.window;
        for id in [SOURCE, ADD, FOLDERS, SEARCH, SHUFFLE, TOGGLE, STOP] {
            w.enable(id, !busy);
        }
        w.enable(QUERY, !busy && w.source() != Source::Popular);
        for id in [PLAY, PREV, NEXT] {
            w.enable(id, !busy && !self.results.songs.is_empty());
        }
        w.enable(BACK, !busy && self.page > 1);
        let more = self.results.total.map_or(self.page < 1000, |n| {
            usize::from(self.page) * catalog::PAGE_SIZE < n
        });
        w.enable(MORE, !busy && self.submitted.is_some() && more);
        if busy {
            w.text(INFO, tr("Working…", "处理中…"));
        } else {
            let count = self.results.total.unwrap_or(self.results.songs.len());
            let mut info = format!(
                "{} {}   ·   {} {}",
                tr("Page", "页码"),
                self.page,
                count,
                tr("tracks", "首")
            );
            if self.results.skipped != 0 {
                info.push_str(&format!(
                    "   ·   {} {}",
                    tr("Skipped", "跳过"),
                    self.results.skipped
                ));
            }
            w.text(INFO, &info);
        }
    }

    fn clear_results(&mut self) -> Result<()> {
        self.results = Page::default();
        self.page = 1;
        self.submitted = None;
        self.window.populate(&[])
    }

    fn reset(&mut self) -> Result<()> {
        self.clear_results()?;
        let w = &self.window;
        w.text(QUERY, "");
        let hint = match w.source() {
            Source::Local => tr("Title, artist or album", "歌名、歌手或专辑"),
            Source::Tag => tr("Genre or instrument, e.g. jazz", "风格或乐器，例如 jazz"),
            Source::Popular => tr("Weekly favorites", "本周热门"),
            Source::Search => tr("Send a search to Jamendo", "输入发送给 Jamendo 的关键词"),
        };
        w.cue(hint);
        w.text(CREDIT, hint);
        w.text(
            SEARCH,
            if w.source() == Source::Popular {
                tr("Refresh", "刷新")
            } else {
                tr("Search", "搜索")
            },
        );
        self.set_busy(false);
        Ok(())
    }

    fn details(&self) {
        let w = &self.window;
        if let Some(song) = w.selected().and_then(|i| self.results.songs.get(i)) {
            let detail = match song {
                Song::Local(t) => {
                    let folder = t.path.parent().and_then(|p| p.file_name());
                    let file = t.path.file_name().unwrap_or_default().to_string_lossy();
                    let path = folder.map_or_else(
                        || file.to_string(),
                        |p| format!(r"{}\{}", p.to_string_lossy(), file),
                    );
                    format!("{}\r\n{}", t.label(), crate::plain(&path))
                }
                Song::Jamendo(t) => t.credit().replace('\n', "\r\n"),
            };
            w.text(CREDIT, &detail);
        }
    }

    fn update(&mut self, reply: Reply) -> Result<()> {
        let w = &self.window;
        match reply {
            Reply::Results(results, page, text) => {
                w.populate(&results.songs)?;
                self.results = results;
                self.page = page;
                w.text(QUERY, &text);
                self.submitted = Some(text);
                if self.results.songs.is_empty() {
                    w.text(
                        CREDIT,
                        if w.source() == Source::Local {
                            tr(
                                "No local results. Add a music folder or change your search.",
                                "没有本地结果。请添加音乐目录，或换个关键词再试。",
                            )
                        } else {
                            tr(
                                "No eligible tracks on this page.",
                                "本页没有符合条件的曲目。",
                            )
                        },
                    );
                } else {
                    self.details();
                }
            }
            Reply::Playing(song) => {
                w.text(CREDIT, &song.credit().replace('\n', "\r\n"));
                self.playing = Some(song);
                self.status = Status::Playing;
            }
            Reply::State(status, path) => {
                self.status = status;
                self.playing = path.and_then(|p| {
                    self.playing
                        .iter()
                        .chain(&self.results.songs)
                        .find(|s| s.matches_path(&p))
                        .cloned()
                });
            }
        }
        let state = match self.status {
            Status::Stopped => tr("Stopped", "未播放"),
            Status::Paused => tr("Paused", "已暂停"),
            Status::Playing => tr("Playing", "正在播放"),
        };
        let title = self
            .playing
            .as_ref()
            .map_or_else(|| "mzk".into(), Song::label);
        w.text(NOW, &format!("{state}   ·   {title}"));
        w.text(
            TOGGLE,
            if self.status == Status::Paused {
                tr("Resume", "继续")
            } else {
                tr("Pause", "暂停")
            },
        );
        Ok(())
    }

    fn change_folders(&mut self, add: bool) -> Result<Option<Job>> {
        let w = &self.window;
        let job = if add {
            w.choose_folder()?.map(Job::Add)
        } else {
            let paths = folders::list()?;
            ensure!(
                !paths.is_empty(),
                "{}",
                tr("No music folders yet.", "还没有添加音乐目录。")
            );
            let labels: Vec<_> = paths
                .iter()
                .map(|p| {
                    format!(
                        "{}  {}",
                        tr("Remove", "移出曲库"),
                        crate::plain(&p.to_string_lossy()).replace('&', "&&")
                    )
                })
                .collect();
            let items = labels
                .iter()
                .enumerate()
                .map(|(i, s)| (i + 1, s.as_str()))
                .collect::<Vec<_>>();
            let choice = w.menu(&items);
            choice
                .checked_sub(1)
                .and_then(|i| paths.into_iter().nth(i))
                .map(Job::Remove)
        };
        if job.is_some() {
            w.set_source(0);
            self.reset()?;
        }
        Ok(job)
    }

    fn action(&mut self, id: usize) -> Result<Option<Job>> {
        let w = &self.window;
        let job = match id {
            ADD | FOLDERS => return self.change_folders(id == ADD),
            SOURCE => {
                self.reset()?;
                let source = self.window.source();
                if !matches!(source, Source::Local | Source::Popular) {
                    return Ok(None);
                }
                Job::Browse(source, String::new(), 1)
            }
            SEARCH => {
                let job = Job::Browse(w.source(), w.query(), 1);
                self.clear_results()?;
                job
            }
            BACK | MORE => {
                // Paging a result set must never submit an edited draft to Jamendo.
                let Some(text) = &self.submitted else {
                    return Ok(None);
                };
                let page = if id == BACK {
                    self.page.saturating_sub(1).max(1)
                } else {
                    self.page + 1
                };
                Job::Browse(w.source(), text.clone(), page)
            }
            PLAY | PREV | NEXT => {
                let selected = w.selected();
                let index = if id == PLAY {
                    selected
                } else {
                    let current = self.playing.as_ref().and_then(|song| {
                        self.results
                            .songs
                            .iter()
                            .position(|other| other.same_track(song))
                    });
                    neighbor(self.results.songs.len(), current.or(selected), id == NEXT)
                };
                let Some(i) = index else { return Ok(None) };
                let song = self
                    .results
                    .songs
                    .get(i)
                    .context("invalid song selection")?;
                w.select(i);
                Job::Play(song.clone())
            }
            SHUFFLE => Job::Shuffle,
            TOGGLE => Job::Control(Control::Toggle),
            STOP => Job::Control(Control::Stop),
            _ => return Ok(None),
        };
        Ok(Some(job))
    }
}

fn event_loop(window: Window) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // Keep polling Windows pipe completions even while the user is idle. Blocking
    // the reactor between commands can leave the previous IPC connection open.
    let (jobs, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let (sender, replies) = mpsc::channel();
    let wake = window.wakeup();
    let worker = std::thread::Builder::new()
        .name("mzk-player".into())
        .spawn(move || {
            runtime.block_on(async {
                while let Some(job) = receiver.recv().await {
                    let probe = matches!(job, Job::Snapshot);
                    if sender.send((probe, execute(job).await)).is_err() {
                        break;
                    }
                    wake();
                }
            });
        })?;
    let mut ui = Desktop {
        window,
        results: Page::default(),
        page: 1,
        submitted: None,
        playing: None,
        status: Status::Stopped,
    };
    ui.reset()?;
    jobs.send(Job::Browse(Source::Local, String::new(), 1))?;
    let mut busy = true;
    let mut probing = false;
    ui.set_busy(true);
    loop {
        let w = &ui.window;
        let mut action = w.next()?;
        if action == MENU {
            let mut items = vec![(OPEN, tr("Open library", "打开曲库"))];
            if !busy {
                items.extend([
                    (SHUFFLE, tr("Shuffle local", "本地随机播放")),
                    (0, ""),
                    (PREV, tr("Previous", "上一首")),
                    (NEXT, tr("Next", "下一首")),
                    (TOGGLE, tr("Pause / resume", "暂停 / 继续")),
                    (STOP, tr("Stop", "停止播放")),
                ]);
            }
            items.push((0, ""));
            items.push((EXIT, tr("Exit tray (keep playing)", "退出托盘（保留播放）")));
            action = w.menu(&items);
        }
        match action {
            EXIT => break,
            RESTORE_ICON => {
                if let Err(err) = w.add_icon() {
                    w.show();
                    native::alert(&err.to_string());
                }
            }
            OPEN => w.show(),
            TICK if !busy && !probing && w.visible() => {
                jobs.send(Job::Snapshot)?;
                probing = true;
            }
            DETAILS => ui.details(),
            // A modal menu can consume a posted wake-up. The timer also drains pending replies.
            READY | TICK => {
                let Ok((probe, reply)) = replies.try_recv() else {
                    continue;
                };
                if probe {
                    probing = false;
                } else {
                    busy = false;
                }
                match reply {
                    Ok(result) => ui.update(result)?,
                    Err(err) if !probe => {
                        ui.window.show();
                        ui.window.text(CREDIT, &format!("{err:#}"));
                    }
                    Err(_) => ui
                        .window
                        .text(NOW, tr("Player status unavailable", "暂时无法获取播放状态")),
                }
                if !probe {
                    ui.set_busy(false);
                }
            }
            _ if !busy => match ui.action(action) {
                Ok(Some(job)) => {
                    ui.set_busy(true);
                    jobs.send(job)?;
                    busy = true;
                }
                Ok(None) => {}
                Err(err) => ui.window.text(CREDIT, &format!("{err:#}")),
            },
            _ => {}
        }
    }
    // Let a pending launch finish its identity journal before leaving.
    drop(jobs);
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("mzk tray worker failed"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_navigation_wraps_without_requesting_another_page() {
        assert_eq!(neighbor(0, None, false), None);
        assert_eq!(neighbor(3, Some(2), true), Some(0));
        assert_eq!(neighbor(3, Some(0), false), Some(2));
        assert_eq!(neighbor(3, None, true), Some(0));
    }
}
