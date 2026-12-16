# Jamendo provider review

Reviewed **2026-10-27 (Asia/Singapore)** against official sources:

- [API introduction](https://developer.jamendo.com/v3.0/docs)
- [Tracks endpoint](https://developer.jamendo.com/v3.0/tracks)
- [Application credentials and access](https://developer.jamendo.com/v3.0/authentication)
- [Response codes](https://developer.jamendo.com/v3.0/response-codes)
- [API Terms of Use](https://devportal.jamendo.com/api_terms_of_use), page states last modified September 17, 2013.

The terms allow free non-commercial API use subject to each track's Creative Commons license. Commercial use needs a separate arrangement. Applications must credit the artist and Jamendo and link each track to its Jamendo page. Caching is limited to operational necessity. Offline access to Jamendo music is prohibited. Both the CLI and the tray stream Jamendo tracks for personal listening. Users supply their own local audio separately. Terms may change.

## Optional recovery

By default there is no retry. MZK_JAMENDO_RETRY=1 applies only to mzk p. One extra GET is allowed across the original and fallback searches, after 250–500 ms of jitter. Transport failures and HTTP 408, 502, 503 and 504 qualify. Retry-After, rate limits, authentication failures, API errors, malformed metadata and oversized responses stop immediately. Initial lookups retain 2 s connection and 6 s total limits. Only the retry uses a fresh pool with 6 s connection and 10 s total limits. Each response is capped at 1 MiB. At most three requests precede playback. An accepted player action, an unconfirmed stream and a model response are never replayed. The flag cannot repair a failing audio CDN.

## Credentials and requests

Register an application and supply your own `JAMENDO_CLIENT_ID`. No login/OAuth or client secret is used for public read requests. Do not commit, share or include credentials in diagnostics. The application registration description should point to this published repository. Each user must observe the provider's registration conditions; a bundled shared production ID is deliberately absent.

`GET https://api.jamendo.com/v3.0/tracks/` uses `client_id`, `format=json`, `type=single albumtrack`, `limit=40` and `audioformat=mp31`. The documented `audio` field is the streaming URL. The application never requests `audiodownload` or `/tracks/file?action=download`. The response supplies name, artist, album, duration, `shareurl` and `license_ccurl`, so no resolution request is needed. The default policy fails immediately on HTTP errors and API code 6 (rate limit).

`mzk p` searches the original text in relevance order and makes at most one fragment search if matching fails. Explicit browsing uses one request per page and retains provider order. It never applies automatic scoring or fragment fallback. The [tracks API](https://developer.jamendo.com/v3.0/tracks) documents the parameters used for each view.

| CLI example | Additional parameters |
| --- | --- |
| `mzk search "Clair de lune"` | `search=<original text>`, `order=relevance` |
| `mzk discover` | `order=popularity_week`, `groupby=artist_id` |
| `mzk discover jazz` | `tags=jazz`, `boost=popularity_week`, `groupby=artist_id` |
| `mzk track <ID>` | `id=<ID>`, first page only |

Pages 1–1000 start at offset `(page - 1) * 40`. A page may contain fewer than 40 tracks after eligibility checks and removal of duplicate IDs. A malformed row is skipped if other tracks parse. A nonempty page with no parsable rows is a schema error. Exact lookups accept 1–20 ASCII digits and discard responses for another ID.

The official authentication page asks applications expecting more than 500,000 hits to contact Jamendo. It gives no explicit time period or fixed requests-per-second entitlement. Each user action has its own request bound. Repeated actions can still be rate-limited.

## License and attribution handling

Candidates must have a recognized Creative Commons URL (BY, BY-SA, BY-ND, BY-NC, BY-NC-SA or BY-NC-ND, versions 1.0/2.0/2.5/3.0/4.0), a Jamendo track backlink matching the track ID and an HTTPS Jamendo streaming URL. Other licenses, localized license paths or CDN hostnames are rejected conservatively. Music remains owned and licensed by its rightsholders. mpv must confirm loading before mzk reports playback.

Every successful Jamendo play displays the supplied artist and title, a Jamendo credit with track link, and the per-track license link marked as an unmodified stream. mzk neither edits music nor offers a download, performance, synchronization or redistribution license. No logos are copied and Jamendo is not presented as this application's author. MIT applies only to first-party software and documentation.

## Privacy and practical limits

Jamendo queries, tags, track IDs and client ID are sent directly to the provider over TLS. Stream access exposes the listener's network address to Jamendo/CDN. mpv handles its network requests and transient memory buffers. mzk has no server, telemetry or persistent Jamendo result cache, audio files or search history. Local library operations do not query Jamendo. Provider-side collection and availability are outside mzk's control.

The catalog may lack a named composition or popular artist. Text is not interpreted semantically. The provider's own free-text search can use tags or similar artists internally; mzk only scores returned text fields. Unknown hosts are not scraped, extracted or resolved through unofficial services. No DRM or website parsing path exists.

Real service and playback evidence, including blocked conditions, is tracked separately in [VERIFICATION.md](VERIFICATION.md). Synthetic fixtures are explicitly labeled in source and do not represent recorded Jamendo responses.

The documentation's public read-only testing client was tried once on the review date and returned code 11 (Suspended Application). Do not rely on that example client for this application. Subsequent live checks with a registered ID are listed in VERIFICATION.md.
