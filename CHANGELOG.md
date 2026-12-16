# Changelog

## 0.1.0-alpha.4

Add opt-in metadata recovery for mzk p. One retry budget spans both searches, before any player operation. Report actual request count on success. Preserve default behavior and local CLI, tray and player state.

为在线点歌增加可选的元数据请求恢复。两次搜索共用一次重试额度，播放器操作不重试。

## 0.1.0-alpha.3

- Add machine-v1 for offline search, conditional playback, full-catalog sampling and verified player controls.
- Accept mpv v-prefixed version reports. Recognize equivalent Windows drive paths returned by mpv.
- 保留原命令和托盘，新增带版本的本地曲库接口，修复 Windows 路径和 mpv 版本识别。

## 0.1.0-alpha.2

- Browse local music folders offline, search Unicode titles, artists and albums, and play by result number or shuffle a single match.
- Browse Jamendo search results, weekly favorites and tags by page. Play an exact track ID while retaining the original `mzk p` selection policy.
- Launch the Windows tray with `mzk-tray.exe` or `mzk tray`. The tray and CLI control the same verified mpv process. Add `mzk player status|pause|resume|toggle|stop` on both platforms.
- Windows archives now include the separate desktop executable. Existing player state remains compatible.
- Update the locked versions of serde_json to 1.0.157, url to 2.5.9 and form_urlencoded to 1.2.3. Replace yanked serde and pin-project-lite releases with compatible patches.

## 0.1.0-alpha.1

- Initial one-command Jamendo launcher, bounded literal character matching and randomized selection.
- Detached mpv lifecycle, local IPC identity validation, replacement and playback-state confirmation.
- Offline HTTP/IPC/process tests and Windows/Linux CI.
- MIT software license; provider/music licensing remains separate. Live mpv/audio acceptance remains unverified; see docs/VERIFICATION.md.
