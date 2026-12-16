use crate::{plain, unsafe_display};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{collections::HashSet, time::Duration};

const API: &str = "https://api.jamendo.com/v3.0/tracks/";
const MAX_RESPONSE: usize = 1024 * 1024;
pub const PAGE_SIZE: usize = 40;

#[derive(Debug, Clone, Copy)]
pub enum Browse<'a> {
    Search(&'a str),
    Popular,
    Tag(&'a str),
    Id(&'a str),
}

pub fn valid_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_digit())
}

#[derive(Clone, Debug, Deserialize)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub artist_name: String,
    #[serde(default)]
    pub album_name: String,
    pub audio: String,
    pub shareurl: String,
    pub license_ccurl: String,
    pub duration: f64,
}

fn url_at(value: &str, domain: &str, https_only: bool) -> Option<reqwest::Url> {
    if value.chars().any(unsafe_display) {
        return None;
    }
    let u = reqwest::Url::parse(value).ok()?;
    let host = u.host_str()?;
    ((u.scheme() == "https" || (!https_only && u.scheme() == "http"))
        && (host == domain || host.ends_with(&format!(".{domain}")))
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && u.fragment().is_none())
    .then_some(u)
}

impl Track {
    pub fn eligible(&self) -> bool {
        let license_ok =
            url_at(&self.license_ccurl, "creativecommons.org", false).is_some_and(|u| {
                let parts: Vec<_> = u.path().trim_matches('/').split('/').collect();
                parts.len() == 3
                    && parts[0] == "licenses"
                    && ["by", "by-sa", "by-nd", "by-nc", "by-nc-sa", "by-nc-nd"].contains(&parts[1])
                    && ["1.0", "2.0", "2.5", "3.0", "4.0"].contains(&parts[2])
            });
        valid_id(&self.id)
            && self.duration.is_finite()
            && self.duration > 0.0
            && [&self.name, &self.artist_name, &self.album_name]
                .iter()
                .all(|s| s.len() <= 4096)
            && [&self.name, &self.artist_name]
                .iter()
                .all(|s| s.chars().any(|c| !unsafe_display(c) && !c.is_whitespace()))
            && self.audio.len() <= 8192
            && self.shareurl.len() <= 2048
            && self.license_ccurl.len() <= 256
            && url_at(&self.audio, "jamendo.com", true).is_some()
            && url_at(&self.shareurl, "jamendo.com", true).is_some_and(|u| {
                u.path()
                    .strip_prefix("/track/")
                    .and_then(|p| p.split('/').next())
                    == Some(self.id.as_str())
            })
            && license_ok
    }

    pub fn label(&self) -> String {
        format!("{} — {}", plain(&self.artist_name), plain(&self.name))
    }

    pub fn credit(&self) -> String {
        format!(
            "{}\nJamendo · {}\nLicense: {} (unmodified stream)",
            self.label(),
            self.shareurl,
            self.license_ccurl
        )
    }

    pub fn attribution(&self) -> String {
        format!("playing {}", self.credit())
    }

    #[cfg(test)]
    pub(crate) fn fixture(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            artist_name: "Test Artist".into(),
            album_name: "Test Album".into(),
            audio: "https://prod-1.storage.jamendo.com/test.mp3".into(),
            shareurl: format!("https://www.jamendo.com/track/{id}"),
            license_ccurl: "https://creativecommons.org/licenses/by/4.0/".into(),
            duration: 120.0,
        }
    }
}

#[derive(Deserialize)]
struct Response {
    headers: Headers,
    results: Vec<Row>,
}

// Decode each row against the typed schema, including duplicate-field checks.
#[derive(Deserialize)]
#[serde(untagged)]
enum Row {
    Valid(Box<Track>),
    Malformed(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct Headers {
    status: String,
    code: u32,
}

// One optional retry shared by the original search and its fragment fallback.
// Nothing after selection (including mpv IPC) is inside this boundary.
#[derive(Default)]
struct Budget {
    retry: bool,
    attempts: usize,
}
#[derive(Debug)]
struct Transient(&'static str);
impl std::fmt::Display for Transient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Transient {}
fn transport(error: reqwest::Error) -> anyhow::Error {
    Transient(if error.is_timeout() {
        "Jamendo metadata timed out"
    } else if error.is_connect() {
        "Jamendo connection failed"
    } else {
        "Jamendo metadata interrupted"
    })
    .into()
}
pub struct Jamendo {
    client: reqwest::Client,
    client_id: String,
    endpoint: String,
    timeout: Duration,
}

impl Jamendo {
    pub fn new(client_id: String) -> Result<Self> {
        Self::with_endpoint(client_id, API.into(), Duration::from_secs(6))
    }

    fn with_endpoint(client_id: String, endpoint: String, timeout: Duration) -> Result<Self> {
        if client_id.trim().is_empty() || client_id == "your_client_id" || client_id.len() > 256 {
            bail!(
                "set JAMENDO_CLIENT_ID to your application's client ID from https://devportal.jamendo.com/"
            );
        }
        let client = Self::client(2, timeout)?;
        Ok(Self {
            client,
            client_id,
            endpoint,
            timeout,
        })
    }

    fn client(connect: u64, timeout: Duration) -> Result<reqwest::Client> {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(connect))
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .user_agent(concat!("mzk/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("could not initialize HTTPS client")
    }

    pub async fn search(&self, query: &str) -> Result<Vec<Track>> {
        self.request(Browse::Search(query), 1).await
    }

    /// One page in provider order, before any automatic matching or fragment fallback.
    pub async fn browse(&self, mode: Browse<'_>, page: u16) -> Result<Vec<Track>> {
        if !(1..=1000).contains(&page) {
            bail!("Jamendo page must be between 1 and 1000");
        }
        match mode {
            Browse::Search(text) | Browse::Tag(text) => {
                crate::cli::validate_text(text).map_err(anyhow::Error::msg)?;
            }
            Browse::Id(id) => {
                if page != 1 || !valid_id(id) {
                    bail!("Jamendo track ID must be 1–20 digits and uses page 1 only");
                }
            }
            Browse::Popular => {}
        }
        let mut seen = HashSet::new();
        let mut tracks = self.request(mode, page).await?;
        tracks.retain(|track| {
            !matches!(mode, Browse::Id(id) if id != track.id)
                && track.eligible()
                && seen.insert(track.id.clone())
        });
        Ok(tracks)
    }

    async fn request(&self, mode: Browse<'_>, page: u16) -> Result<Vec<Track>> {
        self.fetch(mode, page, &mut Budget::default()).await
    }

    async fn fetch(&self, mode: Browse<'_>, page: u16, budget: &mut Budget) -> Result<Vec<Track>> {
        budget.attempts += 1;
        match self.attempt(&self.client, mode, page).await {
            Err(e) if budget.retry && e.is::<Transient>() => {
                budget.retry = false;
                tokio::time::sleep(Duration::from_millis(rand::random_range(250..=500))).await;
                // A second 2 s handshake can fail for the same reason as the first.
                // Reconnect with a fresh pool and a longer, still bounded deadline.
                let client = Self::client(
                    6,
                    self.timeout.saturating_mul(2).min(Duration::from_secs(10)),
                )?;
                budget.attempts += 1;
                self.attempt(&client, mode, page).await
            }
            result => result,
        }
    }

    async fn attempt(
        &self,
        client: &reqwest::Client,
        mode: Browse<'_>,
        page: u16,
    ) -> Result<Vec<Track>> {
        let mut request = client.get(&self.endpoint).query(&[
            ("client_id", self.client_id.as_str()),
            ("format", "json"),
            ("limit", &PAGE_SIZE.to_string()),
            ("type", "single albumtrack"),
            ("audioformat", "mp31"),
        ]);
        if page > 1 {
            request = request.query(&[("offset", usize::from(page - 1) * PAGE_SIZE)]);
        }
        let request = match mode {
            Browse::Search(text) => request.query(&[("search", text), ("order", "relevance")]),
            Browse::Popular => {
                request.query(&[("order", "popularity_week"), ("groupby", "artist_id")])
            }
            Browse::Tag(tag) => request.query(&[
                ("tags", tag),
                ("boost", "popularity_week"),
                ("groupby", "artist_id"),
            ]),
            Browse::Id(id) => request.query(&[("id", id)]),
        };
        let response = request.send().await.map_err(transport)?;
        if matches!(response.status().as_u16(), 408 | 502 | 503 | 504)
            && !response
                .headers()
                .contains_key(reqwest::header::RETRY_AFTER)
        {
            return Err(Transient(match response.status().as_u16() {
                408 => "Jamendo HTTP 408",
                502 => "Jamendo HTTP 502",
                503 => "Jamendo HTTP 503",
                _ => "Jamendo HTTP 504",
            })
            .into());
        }
        if !response.status().is_success() {
            bail!("Jamendo HTTP {} (no retry)", response.status().as_u16());
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE as u64)
        {
            bail!("Jamendo response exceeds 1 MiB");
        }
        let mut response = response;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            if bytes.len() + chunk.len() > MAX_RESPONSE {
                bail!("Jamendo response exceeds 1 MiB");
            }
            bytes.extend_from_slice(&chunk);
        }
        let parsed: Response = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("Jamendo returned invalid JSON/schema"))?;
        if !["success", "succeed"].contains(&parsed.headers.status.as_str())
            || parsed.headers.code != 0
        {
            bail!("Jamendo API error code {} (no retry)", parsed.headers.code);
        }
        // A malformed row cannot hide a valid sibling. A broken schema across
        // the whole page is an error, so it never triggers a fragment retry.
        let empty = parsed.results.is_empty();
        let tracks: Vec<Track> = parsed
            .results
            .into_iter()
            .take(PAGE_SIZE)
            .filter_map(|item| match item {
                Row::Valid(track) => Some(*track),
                Row::Malformed(_) => None,
            })
            .collect();
        if !empty && tracks.is_empty() {
            bail!("Jamendo returned invalid JSON/schema");
        }
        Ok(tracks)
    }

    pub async fn select(&self, original: &str, rng: &mut impl rand::Rng) -> Result<(Track, usize)> {
        self.select_with_retry(original, rng, false).await
    }

    pub async fn select_with_retry(
        &self,
        original: &str,
        rng: &mut impl rand::Rng,
        retry: bool,
    ) -> Result<(Track, usize)> {
        let mut budget = Budget { retry, attempts: 0 };
        let tracks = self.fetch(Browse::Search(original), 1, &mut budget).await?;
        if let Some(t) = crate::matching::choose(original, &tracks, rng) {
            return Ok((t.clone(), budget.attempts));
        }
        if let Some(fragment) = crate::matching::fragment(original, rng) {
            let tracks = self
                .fetch(Browse::Search(&fragment), 1, &mut budget)
                .await?;
            // The fragment becomes the matching query; unrelated discovery is deliberately omitted.
            if let Some(t) = crate::matching::choose(&fragment, &tracks, rng) {
                return Ok((t.clone(), budget.attempts));
            }
        }
        if budget.attempts > 2 {
            bail!("no playable, licensed character match after bounded search (3 requests)")
        }
        bail!("no playable, licensed character match after bounded search (at most 2 requests)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::StdRng};
    use std::sync::{Arc, Mutex};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[tokio::test]
    #[ignore = "requires JAMENDO_CLIENT_ID and internet; metadata only, never playback"]
    async fn live_provider_metadata() {
        let provider =
            Jamendo::new(std::env::var("JAMENDO_CLIENT_ID").expect("set JAMENDO_CLIENT_ID"))
                .unwrap();
        let start = std::time::Instant::now();
        let result = provider.search("piano").await;
        eprintln!(
            "live_metadata api_requests=1 request_elapsed_ms={}",
            start.elapsed().as_millis()
        );
        let tracks = result.unwrap();
        let eligible = tracks.iter().filter(|t| t.eligible()).count();
        eprintln!(
            "live_metadata api_requests=1 search_ms={} returned={} eligible={eligible}",
            start.elapsed().as_millis(),
            tracks.len()
        );
        assert!(
            eligible > 0,
            "no eligible licensed streams in live response"
        );
    }

    struct Mock {
        url: String,
        requests: Arc<Mutex<Vec<String>>>,
        task: tokio::task::JoinHandle<()>,
    }
    impl Drop for Mock {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    async fn mock(responses: Vec<(u16, String)>, delay: Duration) -> Mock {
        mock_with_headers(responses, delay, "").await
    }
    async fn mock_with_headers(
        responses: Vec<(u16, String)>,
        delay: Duration,
        headers: &'static str,
    ) -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let saved = requests.clone();
        let task = tokio::spawn(async move {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                loop {
                    let mut buf = [0u8; 1024];
                    let n = stream.read(&mut buf).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&buf[..n]);
                    if request.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                saved
                    .lock()
                    .unwrap()
                    .push(String::from_utf8(request).unwrap());
                tokio::time::sleep(delay).await;
                let response = format!(
                    "HTTP/1.1 {status} Mock\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        Mock {
            url,
            requests,
            task,
        }
    }

    fn row(id: &str, name: &str) -> serde_json::Value {
        serde_json::json!({
            "id":id, "name":name, "artist_name":"Test Artist", "album_name":"",
            "audio":"https://prod-1.storage.jamendo.com/test.mp3",
            "shareurl":format!("https://www.jamendo.com/track/{id}"),
            "license_ccurl":"https://creativecommons.org/licenses/by/4.0/", "duration":30
        })
    }

    fn page(results: Vec<serde_json::Value>) -> String {
        serde_json::json!({"headers":{"status":"success","code":0},"results":results}).to_string()
    }

    fn response(name: Option<&str>) -> String {
        page(name.into_iter().map(|name| row("1", name)).collect())
    }

    fn client(m: &Mock, timeout: Duration) -> Jamendo {
        Jamendo::with_endpoint("secret-marker".into(), m.url.clone(), timeout).unwrap()
    }

    #[tokio::test]
    async fn full_original_query_one_request() {
        let m = mock(vec![(200, response(Some("Clair de lune")))], Duration::ZERO).await;
        let (_, count) = client(&m, Duration::from_secs(2))
            .select("Clair de lune", &mut StdRng::seed_from_u64(2))
            .await
            .unwrap();
        assert_eq!(count, 1);
        let requests = m.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let url = reqwest::Url::parse(&format!(
            "http://mock{}",
            requests[0].split_whitespace().nth(1).unwrap()
        ))
        .unwrap();
        assert_eq!(
            url.query_pairs().find(|(k, _)| k == "search").unwrap().1,
            "Clair de lune"
        );
    }
    #[tokio::test]
    async fn browse_pages_use_distinct_queries_and_no_fragment_search() {
        let m = mock(vec![(200, response(None)); 4], Duration::ZERO).await;
        let api = client(&m, Duration::from_secs(2));
        for (mode, page) in [
            (Browse::Search("雨夜 & jazz"), 2),
            (Browse::Popular, 1000),
            (Browse::Tag("piano"), 3),
            (Browse::Id("456"), 1),
        ] {
            assert!(api.browse(mode, page).await.unwrap().is_empty());
        }
        let requests = m.requests.lock().unwrap();
        assert_eq!(requests.len(), 4);
        let parameters = |index: usize| {
            let path = requests[index].split_whitespace().nth(1).unwrap();
            reqwest::Url::parse(&format!("http://mock{path}"))
                .unwrap()
                .query_pairs()
                .into_owned()
                .collect::<std::collections::HashMap<_, _>>()
        };
        let search = parameters(0);
        assert_eq!(search["search"], "雨夜 & jazz");
        assert_eq!(search["order"], "relevance");
        assert_eq!(search["limit"], "40");
        assert_eq!(search["offset"], "40");
        let popular = parameters(1);
        assert_eq!(popular["order"], "popularity_week");
        assert_eq!(popular["groupby"], "artist_id");
        assert_eq!(popular["offset"], "39960");
        assert!(!popular.contains_key("search"));
        let tag = parameters(2);
        assert_eq!(tag["tags"], "piano");
        assert_eq!(tag["boost"], "popularity_week");
        assert_eq!(tag["groupby"], "artist_id");
        assert_eq!(tag["offset"], "80");
        assert_eq!(parameters(3)["id"], "456");
    }

    #[tokio::test]
    async fn browse_returns_only_eligible_rows_in_order_and_exact_ids() {
        let mut unlicensed = row("1", "invalid");
        unlicensed["license_ccurl"] = "".into();
        let mut rows = vec![
            serde_json::json!({"name":"incomplete"}),
            unlicensed,
            row("9", "First\n\u{202e}"),
            row("1", "Second"),
            row("9", "Duplicate"),
        ];
        rows.resize(40, serde_json::Value::Null);
        rows.push(row("3", "Outside requested page"));
        let m = mock(vec![(200, page(rows)); 3], Duration::ZERO).await;
        let api = client(&m, Duration::from_secs(2));
        let hits = api.browse(Browse::Search("unrelated"), 1).await.unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].label(), "Test Artist — First");
        assert_eq!(hits[1].id, "1");
        assert_eq!(
            hits[0].attribution(),
            format!("playing {}", hits[0].credit())
        );
        assert!(!hits[0].credit().contains(&hits[0].audio));
        let exact = api.browse(Browse::Id("1"), 1).await.unwrap();
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].name, "Second");
        assert!(api.browse(Browse::Id("2"), 1).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn invalid_browse_requests_never_reach_provider() {
        let m = mock(vec![(200, response(None))], Duration::ZERO).await;
        let api = client(&m, Duration::from_secs(2));
        for (mode, page) in [
            (Browse::Search(""), 1),
            (Browse::Popular, 0),
            (Browse::Tag("jazz"), 1001),
            (Browse::Tag(" "), 1),
            (Browse::Id("1"), 2),
            (Browse::Id("１"), 1),
            (Browse::Id("1&limit=100"), 1),
            (Browse::Id("123456789012345678901"), 1),
        ] {
            assert!(api.browse(mode, page).await.is_err());
        }
        assert!(m.requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn fallback_is_once_and_short_query_never_fragments() {
        for (query, expected) in [("明天一定晴天", 2), ("a", 1)] {
            let m = mock(
                vec![(200, response(None)), (200, response(None))],
                Duration::ZERO,
            )
            .await;
            assert!(
                client(&m, Duration::from_secs(2))
                    .select(query, &mut StdRng::seed_from_u64(1))
                    .await
                    .is_err()
            );
            assert_eq!(m.requests.lock().unwrap().len(), expected);
        }
        let query = "Clair de lune";
        let fragment = crate::matching::fragment(query, &mut StdRng::seed_from_u64(7)).unwrap();
        let m = mock(
            vec![(200, response(None)), (200, response(Some(&fragment)))],
            Duration::ZERO,
        )
        .await;
        assert_eq!(
            client(&m, Duration::from_secs(2))
                .select(query, &mut StdRng::seed_from_u64(7))
                .await
                .unwrap()
                .1,
            2
        );
    }
    #[tokio::test]
    async fn transient_recovery_is_read_only_and_bounded() {
        let m = mock(
            vec![(503, "untrusted".into()), (200, response(Some("Moon")))],
            Duration::ZERO,
        )
        .await;
        let (track, n) = client(&m, Duration::from_secs(2))
            .select_with_retry("Moon", &mut StdRng::seed_from_u64(4), true)
            .await
            .unwrap();
        assert_eq!(track.name, "Moon");
        assert_eq!(n, 2);
        {
            let sent = m.requests.lock().unwrap();
            assert_eq!(sent.len(), 2);
            assert_eq!(sent[0], sent[1]);
        }
        let m = mock(
            vec![
                (502, String::new()),
                (200, response(None)),
                (504, String::new()),
                (200, response(Some("Moon"))),
            ],
            Duration::ZERO,
        )
        .await;
        let err = client(&m, Duration::from_secs(2))
            .select_with_retry("Moon", &mut StdRng::seed_from_u64(4), true)
            .await
            .unwrap_err();
        assert_eq!(m.requests.lock().unwrap().len(), 3);
        assert!(err.to_string().contains("504"));
        for status in [400, 401, 403, 429, 500, 200] {
            let m = mock(
                vec![
                    (status, "secret-marker".into()),
                    (200, response(Some("Moon"))),
                ],
                Duration::ZERO,
            )
            .await;
            let err = client(&m, Duration::from_secs(2))
                .select_with_retry("Moon", &mut StdRng::seed_from_u64(4), true)
                .await
                .unwrap_err();
            assert_eq!(m.requests.lock().unwrap().len(), 1);
            assert!(!err.to_string().contains("secret-marker"));
        }
    }
    #[tokio::test]
    async fn retry_after_stops_automatic_recovery() {
        let m = mock_with_headers(
            vec![(503, String::new()), (200, response(Some("Moon")))],
            Duration::ZERO,
            "Retry-After: 30\r\n",
        )
        .await;
        assert!(
            client(&m, Duration::from_secs(2))
                .select_with_retry("Moon", &mut StdRng::seed_from_u64(4), true)
                .await
                .is_err()
        );
        assert_eq!(m.requests.lock().unwrap().len(), 1);
    }
    #[tokio::test]
    async fn slower_second_response_has_room_to_finish() {
        let m = mock(
            vec![(200, response(Some("Moon"))); 2],
            Duration::from_millis(220),
        )
        .await;
        let (_, attempts) = client(&m, Duration::from_millis(150))
            .select_with_retry("Moon", &mut StdRng::seed_from_u64(4), true)
            .await
            .unwrap();
        assert_eq!(attempts, 2);
    }
    #[tokio::test]
    async fn recovery_after_timeout() {
        let m = mock(
            vec![(200, response(Some("Moon"))); 2],
            Duration::from_millis(300),
        )
        .await;
        let err = client(&m, Duration::from_millis(80))
            .select_with_retry("Moon", &mut StdRng::seed_from_u64(4), true)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("timed out"));
        assert_eq!(m.requests.lock().unwrap().len(), 2);
    }
    #[tokio::test]
    async fn network_errors_are_bounded_and_redacted() {
        for (status, body, expected) in [
            (429, "secret-marker".into(), "HTTP 429"),
            (500, "oops".into(), "HTTP 500"),
            (200, "not json secret-marker".into(), "invalid JSON"),
            (
                200,
                response(Some("track")).replace("\"id\":\"1\"", "\"id\":\"2\",\"id\":\"1\""),
                "invalid JSON",
            ),
            (
                200,
                page(vec![serde_json::json!({"name":"secret-marker"})]),
                "invalid JSON",
            ),
            (200, "x".repeat(MAX_RESPONSE + 1), "exceeds"),
            (
                200,
                r#"{"headers":{"status":"failed","code":6},"results":[]}"#.into(),
                "code 6",
            ),
        ] {
            let m = mock(vec![(status, body)], Duration::ZERO).await;
            let error = client(&m, Duration::from_secs(2))
                .select("test query", &mut StdRng::seed_from_u64(1))
                .await
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("secret-marker"));
            assert_eq!(m.requests.lock().unwrap().len(), 1);
        }
        let m = mock(vec![(200, response(None))], Duration::from_millis(300)).await;
        let error = client(&m, Duration::from_millis(50))
            .search("q")
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("timed out"));
        assert!(!error.contains("secret-marker"));
        assert_eq!(m.requests.lock().unwrap().len(), 1);
    }
    #[test]
    fn credentials_and_license_filter() {
        assert!(
            Jamendo::new("".into())
                .err()
                .unwrap()
                .to_string()
                .contains("JAMENDO_CLIENT_ID")
        );
        let mut t = Track::fixture("1", "track");
        assert!(t.eligible());
        for url in [
            "file:///etc/passwd",
            "http://api.jamendo.com/a",
            "https://jamendo.com.evil.test/a",
            "https://user:pass@api.jamendo.com/a",
        ] {
            t.audio = url.into();
            assert!(!t.eligible());
        }
        t = Track::fixture("1", "track");
        t.shareurl = "https://www.jamendo.com/track/123".into();
        assert!(!t.eligible());
        t = Track::fixture("1", "\u{2066}\r\n");
        assert!(!t.eligible());
        t = Track::fixture("1", "track");
        t.license_ccurl = "https://example.com/license".into();
        assert!(!t.eligible());
        t = Track::fixture("1", "\x1b[31mtrack\n");
        assert!(!t.attribution().contains('\x1b'));
        assert!(t.attribution().contains("Jamendo"));
    }
}
