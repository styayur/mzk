# mzk

设置 MZK_JAMENDO_RETRY=1 可在 mzk p 查询元数据遇到临时错误时重试一次。不会重试播放器操作。

程序调用请参阅[机器接口 v1](docs/MACHINE.md)。命令行和托盘仍共用同一播放器。

用 Windows 系统托盘或命令行点歌。两个入口共用一个独立的 mpv，可以在终端选歌，再从托盘暂停、继续或停止。

[English](README.md) · [发行版本](https://github.com/styayur/mzk/releases) · [验证记录](docs/VERIFICATION.md)

**[0.1.0-alpha.4](https://github.com/styayur/mzk/releases/tag/v0.1.0-alpha.4) · Alpha。** 下载并解压对应平台的 ZIP 文件。Windows 与 Linux x86-64 都有 CLI，Windows 版另含系统托盘程序。真实串流与听感记录见验证文档。

## 从桌面开始

1. 安装可信的 [mpv](https://mpv.io/installation/) **0.40 或更新版本**，需要音频输出和 JSON IPC。将目录加入 PATH，或把 `MZK_MPV` 设为可执行文件的绝对路径。Windows 可用「编辑账户的环境变量」设置，修改后重新启动 mzk。程序不下载也不附带 mpv。
2. 双击 `mzk-tray.exe`。在「本地曲库」点「添加目录」选择自己的音乐文件夹。无需终端、账号或 Jamendo ID。也可以从任意 Windows 终端运行 `mzk tray`。
3. 输入歌名、歌手或专辑后回车，双击结果播放。输入框留空再搜索可重新扫描全部目录。「上一首」「下一首」在本页按顺序切换，「本地随机」从全部本地歌曲中抽取一首。每次播放一首，结束后 mpv 自动退出。
4. 关闭窗口或按 Esc 收起到通知区域。左键托盘图标或再次启动可打开曲库，右键可控制播放。选择「退出托盘」会保留当前播放。要停止音乐，请先点「停止」。

界面根据 Windows 显示语言使用中文或英文。托盘不自动开机启动。配置 Jamendo 后，可以用下拉框切换到在线搜索、周热门或标签，查看署名和授权链接。

## 本地曲库与播放控制

命令可在 PowerShell、命令提示符、Windows Terminal 中的其他 Shell 或 Linux 终端使用。将示例路径换成自己的音乐目录。

```text
mzk library add "D:\Music"
mzk library list
mzk local
mzk local "月光"
mzk local "月光" --play 1
mzk local --page 2
mzk local --shuffle
mzk player status
mzk player pause
mzk player resume
mzk player toggle
mzk player stop
mzk library remove "D:\Music"
```

Linux 可用 `mzk library add "$HOME/Music"`。每页 40 首，编号从 1 开始，跨页连续。`--play` 使用相同查询和当前文件列表里的编号。文件变动后请重新查看编号。也可以用 `mzk local "月光" --shuffle` 从匹配项里随机选一首。移出目录只修改曲库配置，保留磁盘上的音乐。

- 每次搜索按需扫描，支持 MP3、FLAC、WAV、M4A、AAC、Ogg、Opus 等扩展名。实际解码取决于 mpv。识别 `歌手 - 曲名.flac`、`歌手/专辑/01 曲名.mp3` 等命名，暂不解析内嵌标签。
- 支持 Unicode 规范化和大小写归一，优先精确匹配。最多 64 个目录、32 层子目录，超过 100,000 个条目会提示缩小范围。跳过链接、重解析点和播放列表。Windows 请选择本地盘符路径。
- 只选可信的音乐目录。本地搜索不会将文件名或关键词发送给 Jamendo。控制播放无需客户端 ID，也不会按进程名称查找或结束其他播放器。

## Jamendo 在线曲库

在 [Jamendo 开发者门户](https://devportal.jamendo.com/)注册应用，接受条款并将自己的客户端 ID 设为 `JAMENDO_CLIENT_ID`。从桌面启动时请使用用户环境变量。程序不自动读取 `.env` 文件。此集成仅供**个人非商业收听**，使用前请阅读[音源条件](docs/PROVIDER.md)。

| 操作 | 命令 |
| --- | --- |
| 原有的一键点歌 | `mzk p "Clair de lune"` |
| 浏览搜索结果 | `mzk search "piano" --page 2` |
| 本周热门，每位歌手一首 | `mzk discover` |
| 按风格或乐器浏览 | `mzk discover jazz` |
| 播放指定曲目 | `mzk track <ID>`，将占位符替换为结果中的数字 ID |

浏览每页只发一个请求，最多返回 40 首。保留提供方顺序，过滤缺失署名、不受信任的流地址和不支持的许可。Jamendo 以独立音乐为主，无法保证收录特定歌手或作品。

`mzk p` 仍按原始 Unicode 文本搜索，按字符重合、连续片段、编辑距离和子序列评分，再加权随机选曲。没有合格结果时最多追加一次片段搜索。没有语义推断。整段输入须作为一个参数传入，例如 `mzk p -- "--help"`。拒绝空白、超过 256 个字素簇或 4096 个 UTF-8 字节的搜索词。

成功播放后显示实际曲目信息。以下仅为在线曲目的输出格式示例。

```text
playing Artist — Track
Jamendo · https://www.jamendo.com/track/TRACK_ID
License: https://creativecommons.org/licenses/by/4.0/ (unmodified stream)
```

## 从源码构建与测试

需要 Rust stable 和本地构建工具。CI 目标为 Windows MSVC 和 Linux GNU x86-64。Windows 需要 MSVC 构建工具及 SDK，Linux 需要 C 编译器和 CMake。

```sh
git clone https://github.com/styayur/mzk.git
cd mzk
cargo build --release --locked --bin mzk
# Windows
cargo build --release --locked --bin mzk-tray
```

程序在 `target/release`。将目录加入 PATH 即可在其他目录使用 CLI。Windows 程序未签名。使用[发行包](https://github.com/styayur/mzk/releases)时，请核对对应的 SHA-256 校验文件。

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets --all-features
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
```

[CI](https://github.com/styayur/mzk/actions/workflows/ci.yml) 执行双平台检查。`test-support` 的模拟播放器不会进入发行包。真实网络、mpv 和交互式桌面属于单独验证项，见[验证记录](docs/VERIFICATION.md)。

## 隐私、故障与许可

- Windows 在 `%LOCALAPPDATA%\mzk` 中保存配置及运行状态。Linux 配置在 `$XDG_CONFIG_HOME/mzk` 或 `~/.config/mzk`，运行状态在 `$XDG_RUNTIME_DIR/mzk-UID`，未设置时使用系统临时目录。曲库只写入 `library.json` 中的目录列表及 `library.lock`。运行时使用 `player.json`、`launch.lock` 和 Linux 临时 socket。
- 不保存搜索历史、歌曲索引、流地址或音频副本。在线请求直接发给 Jamendo，mpv 访问音源服务器。同一用户的进程检查工具可能看到启动参数中的文件路径或流地址。
- 播放前会验证进程身份和 IPC。切歌失败可能中断旧曲，无回滚或无缝切换保证。确认播放表示 mpv 已解码、路径匹配且未暂停或空闲，不能证明扬声器发声。遇到损坏的状态或身份冲突，请按[安全与恢复说明](SECURITY.md)检查，切勿批量终止 mpv。
- CLI 成功返回 0，运行错误返回 1，参数错误返回 2。`MZK_DIAGNOSTICS=1` 可输出播放阶段耗时、请求次数和复用状态。反馈问题请在 [Issues](https://github.com/styayur/mzk/issues) 附上系统、mpv 版本和脱敏指标。

一方代码和文档使用 [MIT](LICENSE)。音乐、mpv 和其他依赖各自遵循原有许可，详见[第三方说明](THIRD_PARTY.md)。
