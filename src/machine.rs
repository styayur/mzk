//! Machine v1. Paths stay in the catalog process.
use mzk::{
    catalog::Song,
    folders,
    library::{self, LocalTrack},
    player::{self, Control, Status},
};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Capabilities {},
    Search {
        #[serde(default)]
        query: String,
        #[serde(default)]
        offset: usize,
        limit: Option<usize>,
    },
    Direct {
        query: String,
    },
    Sample {
        #[serde(default)]
        query: String,
        seed: Option<u64>,
        #[serde(default)]
        exclude: Vec<String>,
        #[serde(default)]
        avoid: Vec<String>,
        #[serde(default)]
        artists: Vec<String>,
        without: Option<String>,
        only: Option<String>,
    },
    Play {
        id: String,
    },
    Player {
        action: String,
    },
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn identity(t: &LocalTrack) -> Result<String> {
    let meta = t.path.metadata().map_err(|_| "catalog_changed")?;
    let time = meta
        .modified()
        .ok()
        .and_then(|x| x.duration_since(std::time::UNIX_EPOCH).ok())
        .ok_or("metadata")?;
    Ok(digest(&format!(
        "local-v1\0{}\0{}\0{}",
        t.path.to_str().ok_or("metadata")?,
        meta.len(),
        time.as_nanos()
    )))
}
fn artist(t: &LocalTrack) -> String {
    if t.artist.is_empty() {
        String::new()
    } else {
        digest(&mzk::matching::normalize(&t.artist))
    }
}
fn row(t: &LocalTrack, id: String) -> Value {
    json!({"id":id,"label":t.label(),"title":t.title,"artist":t.artist,"album":t.album,"artist_id":artist(t)})
}
fn valid(q: &str) -> Result<()> {
    if !q.is_empty() && mzk::cli::validate_text(q).is_err() {
        return Err("invalid_query");
    }
    Ok(())
}
#[derive(Default)]
struct Reservoir<T> {
    weight: u64,
    picked: Option<T>,
}
impl<T> Reservoir<T> {
    fn offer(&mut self, item: T, w: u64, rng: &mut StdRng) {
        self.weight += w;
        if rng.random_range(0..self.weight) < w {
            self.picked = Some(item)
        }
    }
}

async fn execute(req: Request) -> Result<Value> {
    let query = match &req {
        Request::Capabilities {} => {
            return Ok(
                json!({"version":env!("CARGO_PKG_VERSION"),"features":["search","sample","weighted","direct","conditional_play","player","jamendo_retry"]}),
            );
        }
        Request::Player { action } => {
            let cmd = match action.as_str() {
                "status" => Control::Status,
                "pause" => Control::Pause,
                "resume" => Control::Resume,
                "stop" => Control::Stop,
                _ => return Err("invalid_action"),
            };
            let state = match player::control(cmd).await.map_err(|_| "player")? {
                Status::Playing => "playing",
                Status::Paused => "paused",
                Status::Stopped => "stopped",
            };
            return Ok(json!({"state":state}));
        }
        Request::Search { query, .. }
        | Request::Direct { query }
        | Request::Sample { query, .. } => query.as_str(),
        Request::Play { .. } => "",
    };
    valid(query)?;
    let lib = library::scan(&folders::list().map_err(|_| "library")?).map_err(|_| "library")?;
    let tracks = lib.search(query);
    let total = tracks.len();
    match req {
        Request::Search { offset, limit, .. } => {
            let n = limit.unwrap_or(40);
            if n > 256 {
                return Err("limit");
            }
            let rows = tracks
                .into_iter()
                .skip(offset)
                .take(n)
                .map(|t| Ok(row(t, identity(t)?)))
                .collect::<Result<Vec<_>>>()?;
            Ok(json!({"total":total,"offset":offset,"rows":rows,"skipped":lib.skipped}))
        }
        Request::Direct { query } => {
            let mut hits = tracks
                .into_iter()
                .filter(|t| t.title == query || t.label() == query);
            let t = hits.next().ok_or("no_match")?;
            if hits.next().is_some() {
                return Err("ambiguous");
            }
            Ok(json!({"total":1,"track":row(t,identity(t)?)}))
        }
        Request::Play { id } => {
            if !valid_id(&id) {
                return Err("invalid_id");
            }
            for t in tracks {
                if identity(t)? == id {
                    let song = Song::Local(t.clone());
                    if identity(t)? != id {
                        return Err("stale");
                    }
                    song.play().await.map_err(|_| "playback_unconfirmed")?;
                    return Ok(json!({"confirmed":true,"track":row(t,id)}));
                }
            }
            Err("stale")
        }
        Request::Sample {
            seed,
            exclude,
            avoid,
            artists,
            without,
            only,
            ..
        } => {
            for list in [&exclude, &avoid, &artists] {
                if list.len() > 64 || list.iter().any(|s| !valid_id(s)) {
                    return Err("invalid_id");
                }
            }
            if without.iter().chain(only.iter()).any(|s| !valid_id(s)) {
                return Err("invalid_id");
            }
            let mut rng = StdRng::seed_from_u64(seed.unwrap_or_else(rand::random));
            let mut fresh = Reservoir::default();
            let mut old = Reservoir::default();
            let mut count = 0;
            for (i, t) in tracks.iter().enumerate() {
                let a = artist(t);
                if without.as_ref() == Some(&a) || only.as_ref().is_some_and(|id| *id != a) {
                    continue;
                }
                let id = identity(t)?;
                if exclude.contains(&id) {
                    continue;
                }
                count += 1;
                let pool = if avoid.contains(&id) {
                    &mut old
                } else {
                    &mut fresh
                };
                pool.offer((i, id), if artists.contains(&a) { 1 } else { 4 }, &mut rng);
            }
            let relaxed = fresh.picked.is_none();
            let (i, id) = fresh.picked.or(old.picked).ok_or("no_match")?;
            Ok(json!({"total":count,"relaxed":relaxed,"track":row(tracks[i],id)}))
        }
        _ => unreachable!(),
    }
}
fn valid_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub async fn run(input: &str) {
    let result = match serde_json::from_str(input) {
        Ok(req) => execute(req).await,
        Err(_) => Err("invalid_request"),
    };
    match result {
        Ok(value) => println!("{}", json!({"api":1,"ok":true,"result":value})),
        Err(code) => {
            println!("{}", json!({"api":1,"ok":false,"error":code}));
            std::process::exit(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeded_reservoir() {
        let mut rng = StdRng::seed_from_u64(481);
        for n in [10, 100, 1000, 10000] {
            let mut bins = [0; 10];
            for _ in 0..1000 {
                let mut r = Reservoir::default();
                for i in 0..n {
                    r.offer(i, 4, &mut rng);
                }
                bins[r.picked.unwrap() * 10 / n] += 1;
            }
            let chi: f64 = bins.iter().map(|&x| (x as f64 - 100.).powi(2) / 100.).sum();
            assert!(chi < 40., "{bins:?}");
        }
        let mut popular = 0;
        for _ in 0..10000 {
            let mut r = Reservoir::default();
            r.offer(false, 1, &mut rng);
            r.offer(true, 4, &mut rng);
            popular += usize::from(r.picked.unwrap());
        }
        assert!((7750..8250).contains(&popular));
    }
}
