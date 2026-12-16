# Local machine protocol v1 / 本地机器接口

Pass one JSON argument, for example `mzk machine-v1 '{"op":"capabilities"}'`. Successful responses contain api 1, ok true and result. Errors exit 1 with ok false and a fixed error code. Invalid CLI syntax uses normal clap diagnostics. No shell parsing, online access or file arguments in this protocol.

| op | Input and result |
|---|---|
| capabilities | package version and feature names. jamendo_retry advertises optional recovery on the separate p command |
| search | optional literal query, zero-based offset, limit 0–256 (default 40). Returns total, skipped, offset and rows. Use limit 0 for counts. |
| direct | query must uniquely equal a title or display label across all matches. Returns track or ambiguous/no_match. |
| sample | optional query, u64 seed, exclude, avoid, artists, only and without. Returns track, total after hard filtering and relaxed. |
| play | id from a returned track. Re-scan and confirm by IPC. Returns confirmed true and track, or stale/playback_unconfirmed. Never retry automatically. |
| player | action status, pause, resume or stop. Returns state. |

IDs hash the canonical Unicode path, byte length and modification timestamp using SHA-256. Scope is one machine and library. Rank changes and pagination preserve IDs. Moves, removals or changed metadata invalidate them. Identical size and timestamp replacement, same-user races and collisions are outside this guarantee. No snapshot across pages. Artist IDs hash normalized inferred names. An empty artist ID means unknown. IDs are neither secrets nor content fingerprints.

Sampling uses a weighted reservoir for fresh tracks and one for avoided tracks. Hard exclude lists track IDs. only and without select or reject an artist ID. avoid lists soft track exclusions, relaxed only after fresh exhaustion. artists lists artists weighted 1 versus 4. Each list is bounded at 64 IDs. Without weights sampling is uniform. Fixed seeds are for an unchanged scan and binary. The scanner retains its 100,000-entry cap and in-memory sorted collection. Additional sampling state is constant in candidate count.

调用方只传单个 JSON 参数。先查询能力，编号分页仅用于展示，播放必须使用本机返回的 id。路径、长度或修改时间变化会使引用失效，同大小同时间替换和竞争修改仍有限制。exclude 严格排除，avoid 仅在候选耗尽时放宽。confirmed 表示解码和播放器状态已确认，不能证明扬声器可听。