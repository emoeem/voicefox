# voicefox 配置说明

voicefox 的所有可配置项都集中在 `~/.config/voicefox/config.toml`。首次启动时若文件不存在会自动生成默认配置；旧版本配置会在启动时自动迁移，缺失的新字段使用默认值，因此升级后无需手动补全。

也可以用命令行指定其它配置文件：

```bash
voicefox --config /path/to/config.toml
```

所有配置项都支持在**设置页**（`8`）里直接修改，修改后会写回配置文件；键位自定义见本文[键位配置](#键位配置)，默认快捷键见 [KEYBINDINGS.md](../KEYBINDINGS.md)。

## 推荐配置

下面是一份覆盖日常使用、经过整理的推荐配置：开启播放状态记忆与换源、保留桌面通知和封面，本地音乐按需填写目录。直接复制到 `config.toml` 后按注释调整即可。

```toml
[player]
engine = "mpv"
quality = "flac"            # 请求档位：128k / 320k / flac / flac24bit
volume = 80
playback_speed = 1.0
audio_device = "auto"       # "auto" 使用系统默认输出设备
replaygain_mode = "track"   # off / track / album，音量不齐时建议 track
replaygain_preamp = 0.0
replaygain_clip = true      # 预放大后限制削波，防止爆音
channel_mode = "auto"       # auto / stereo / mono / left / right
balance = 0.0               # -1 全左，1 全右
# 均衡器，格式：[{ frequency_hz = 100.0, gain_db = 2.0 }]；留空表示关闭
equalizer_bands = []
fade_in_ms = 0              # 新曲淡入毫秒，0 关闭；如 200
fade_out_ms = 0             # 曲末淡出毫秒，0 关闭；如 800
play_mode = "list-loop"     # list-loop / single-loop / random / list / none
remember_playback_state = true
history_limit = 200

[source]
enabled = ["kw", "kg", "tx", "wy", "mg", "bili"]
default = "kw"
auto_toggle = true          # 播放失败时自动尝试其它音源的同曲匹配
js_first = false            # true = 播放地址先问 JS 音源，失败再回退内置音源
# JS 自定义音源（lx-music user API 协议），数组顺序即解析优先级：
# js_sources = [
#   "https://ghproxy.net/raw.githubusercontent.com/pdone/lx-music-source/main/juhe/latest.js",
# ]
js_sources = []

[lyric]
show_translation = true
show_yrc = true             # 逐字歌词高亮（YRC/QRC）
offset = 0                  # 歌词整体偏移毫秒，正数提前，负数延后

[network]
proxy_url = ""              # 例如 "http://127.0.0.1:7890"
timeout = 15                # HTTP 超时秒数

[ui]
enable_mouse = true
wrap_navigation = true
scroll_amount = 3
page_step = 10              # PgUp/PgDn 键盘翻页步长（滚轮仍用 scroll_amount）
accent_follow_cover = "strong"  # 界面强调色跟随封面主色：off/subtle/strong（true/false 也接受）
aggregate_search = true     # 搜索时聚合所有已启用音源
show_cover = true
cover_protocol = "auto"     # auto / kitty / sixel / iterm2 / halfblocks
max_fps = 20                # 1-60，越小越省电
status_bar_items = [
  "state", "song", "time", "volume", "play-mode", "quality",
]

[notification]
enable = true               # 桌面系统通知（Linux D-Bus）
inApp = true                # TUI 内浮动 toast
inAppTimeout = 4            # toast 停留秒数，运行时限制 1-60
albumCover = true           # 桌面通知附带专辑封面
trackChange = true          # 切歌时发送桌面通知

[integration]
mpris = true                # Linux MPRIS / Waybar / 媒体键，修改后重启生效
now_playing = true          # macOS Now Playing / 触摸栏 / 控制中心，修改后重启生效
listenbrainz_token = ""     # ListenBrainz 用户 token，留空不上报听歌记录

[local_music]
enabled = true
paths = ["/home/user/Music"]  # 改成你的音乐目录，可配置多个
max_depth = 0                 # 扫描深度，0 为不限制

[download]
dir = ""                     # 留空表示 ~/Music/voicefox
# quality = "flac"           # 省略则跟随 player.quality
filename_template = "{singer} - {name}"
concurrency = 4              # 单个文件的分片并发数
concurrent_songs = 2         # 同时下载的歌曲数
multipart = true             # 支持 Range 且超过阈值时多线程分片
multipart_min_size_mb = 5
max_retries = 3              # 网络类失败重试次数，完整性错误不重试
verify_size = true           # 校验落盘字节数
skip_existing = true         # 已存在则跳过
write_tags = true            # 写入标题/歌手/专辑
embed_cover = true           # 嵌入封面
save_lyric = true            # 保存 .lrc 并内嵌歌词
```

### 请求音质与实际音质

`player.quality` 只表示向音源请求的音质档位，不保证音源一定能提供该档位。不同音源可能降级、回退或返回未严格标注码率的地址。

播放开始后，状态栏的 `quality` 字段会优先显示 libmpv 从实际音频流读取的编码、码率和采样率，例如 `MP3 320K 44.1kHz`。如果播放器尚未拿到音频流参数，则暂时显示配置中的请求档位。

## 配置字段说明

### `[player]` 播放器

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `engine` | `"mpv"` | 播放器引擎，目前仅支持 `mpv` |
| `quality` | `"320k"` | 请求音质：`128k` / `320k` / `flac` / `flac24bit` |
| `volume` | `80` | 初始音量 0-100，修改后自动写回 |
| `playback_speed` | `1.0` | 播放速度倍率 |
| `audio_device` | `"auto"` | libmpv 音频输出设备 |
| `replaygain_mode` | `"off"` | ReplayGain：`off` / `track` / `album` |
| `replaygain_preamp` | `0.0` | ReplayGain 预放大（dB） |
| `replaygain_clip` | `false` | 预放大后是否限制削波 |
| `channel_mode` | `"auto"` | `auto` / `stereo` / `mono` / `left` / `right` |
| `balance` | `0.0` | 左右平衡，-1 全左，1 全右 |
| `equalizer_bands` | `[]` | 均衡器频段数组 `[{ frequency_hz, gain_db }]` |
| `fade_in_ms` | `0` | 新曲淡入毫秒，0 关闭 |
| `fade_out_ms` | `0` | 曲末淡出毫秒，0 关闭 |
| `play_mode` | `"list-loop"` | `list-loop` / `single-loop` / `random` / `list` / `none` |
| `remember_playback_state` | `true` | 退出时保存队列与进度，下次启动恢复 |
| `history_limit` | `100` | 播放历史保留条数 |

### `[source]` 音源

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `enabled` | 全部内置音源 | 参与搜索和换源的平台，值为 `kw` / `kg` / `tx` / `wy` / `mg` / `bili` |
| `default` | `"kw"` | 默认音源 |
| `auto_toggle` | `true` | 播放失败时自动尝试其它音源的同曲匹配 |
| `js_first` | `false` | 播放地址解析顺序：默认内置原平台先行、JS 音源回退（坏掉的 JS 脚本不再拖慢可直接播放的歌）；`true` 恢复「JS 音源优先」 |
| `js_sources` | `[]` | JS 音源脚本 URL 或本地路径，数组顺序即优先级。脚本缓存在 `<配置目录>/voicefox/sources`（旧版 `lx-tui/sources` 的内容启动时自动迁移） |
| `musid_stack` | `false` | musid-dli 双栈总闸（V1，实验性 opt-in）：`false` 时全部走内置旧路径。生效还需编译期 feature `musid-dli-adapter` 与按源子 feature（`musid-dli-adapter-netease` 等）；config 开而 feature 关时该面静默走旧路径，启动时 warn 一次 |
| `musid_search` | `false` | 搜索面双栈（单源与聚合同规则）：musid 影子源先行，Err 或尝试预算耗尽后按旧路径重试该源。影子源独立注册，不覆盖内置源 |
| `musid_song_url` | `false` | 流地址面双栈：内置槽位前插 musid 判定，Err 或地址过期后继续既有内置与 JS 兜底链；`js_first` 语义不变 |
| `musid_lyric` | `false` | 歌词面双栈：musid 槽位在 JS 槽位之后、内置 fallback 之前，产物过同一内容门；运行时另需编译期 `musid-dli-adapter-lyrics` 变体，缺 feature 时该面不生效并 warn |
| `musid_parity_probe` | `false` | parity 对账影子模式（纯观测）：恒展示旧路径结果，musid 仅用于后台计数对照（搜索/歌词真双跑；流地址面只做失败侧对账，避免双倍平台配额），不阻塞用户路径 |

以上 5 个 `musid_*` 字段配置形状恒定（不随编译 feature 变化）、默认全部关闭，关闭时行为与 V0 完全一致；路由判定、回退计数与 parity 归一口径见 [`MUSID_DLI_ADAPTER.md`](MUSID_DLI_ADAPTER.md) §11。

### `[lyric]` 歌词

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `show_translation` | `true` | 显示翻译歌词 |
| `show_yrc` | `true` | 显示逐字歌词高亮 |
| `offset` | `0` | 歌词时间偏移毫秒，正数提前，负数延后 |

### `[network]` 网络

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `proxy_url` | `""` | HTTP 代理，如 `http://127.0.0.1:7890` |
| `timeout` | `15` | 请求超时秒数（1-300） |

两项对全部在线音源生效，包括运行在 musid-dli 引擎上的 joox 与千千（代理/超时注入随 2026-12-05 的依赖跟进接通，`docs/MUSID_DLI_ADAPTER.md` §16；此前这两源恒直连）。在设置页修改后即时生效，无需重启。

### `[ui]` 界面

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `enable_mouse` | `true` | 启用鼠标支持 |
| `wrap_navigation` | `true` | 列表选择是否循环 |
| `scroll_amount` | `3` | 滚轮滚动步长 |
| `page_step` | `10` | PgUp/PgDn 键盘翻页步长（1-100）。设置页「界面 → 翻页步长」可循环 5/10/15/20 |
| `accent_follow_cover` | `"strong"` | 界面强调色跟随专辑封面主色：`off` / `subtle` / `strong`（也接受 `true`=`strong`、`false`=`off`；灰调封面自动回落主题色）。设置页「界面 → 封面主色跟随」可循环切换 |
| `aggregate_search` | `true` | 聚合搜索所有已启用音源 |
| `show_cover` | `true` | 显示封面 |
| `cover_protocol` | `"auto"` | `auto` / `kitty` / `sixel` / `iterm2` / `halfblocks`。`auto` 在启动时向终端查询支持的图形协议，`halfblocks` 不发送任何图形序列。设置页「界面 → 高清封面」在取值为 `halfblocks` 时显示关闭、其余取值显示开启，切换时关闭写入 `halfblocks`、开启写入 `auto`，因此经开关切换会覆盖显式指定的协议 |
| `max_fps` | `20` | 渲染帧率上限 1-60 |
| `visualizer` | `"off"` | 频谱可视化：`off` / `bars`。`bars` 采集系统输出监视流画柱状频谱（Linux，需要 parec（pulseaudio-utils / pipewire-pulse）或 pw-record），`w` 键运行时切换 |
| `status_bar_items` | 全部字段 | 状态栏内容与顺序，见下表 |

`status_bar_items` 支持以下字段：

| 字段 | 显示内容 |
|------|----------|
| `state` | 播放、暂停、缓冲、停止或空闲状态 |
| `source` | 当前歌曲实际使用的内置音源或 JS 脚本名称 |
| `sort` | 收藏、历史和本地音乐页面的当前排序方式 |
| `song` | 当前歌曲名与歌手 |
| `time` | 当前进度与歌曲时长 |
| `volume` | 播放音量 |
| `play-mode` | 列表循环、单曲循环、随机等播放模式 |
| `quality` | 实际播放音频的编码、码率和采样率；尚未获取时显示请求音质 |
| `queue` | 当前歌曲在播放队列中的位置 |
| `js-source-state` | JS 自定义音源是否可用 |

字段按数组顺序从左到右显示，窄终端放不下的后续字段会自动省略；未知字段在加载时忽略，重复字段自动去重。窄终端建议只保留 `state`、`song`、`time`、`volume`、`play-mode` 和 `quality`。

搜索结果页中，选中歌曲后按 `@` 会用该歌曲的歌手名继续搜索，按 `#` 会用专辑名继续搜索；如果选中的是哔哩哔哩视频，`@` 会自动限定到哔哩哔哩音源，适合继续查找同一 UP 主的内容。

### 音源健康检测

进入设置页（`8`），将焦点切换到 **JS 音源** 面板后按 `h`，或点击面板中的“检测”。voicefox 会并发对当前启用的内置音源和已加载的 JS 音源执行轻量搜索，并显示每个音源的成功状态、延迟、返回数量和失败原因。

健康检测结果用于快速判断搜索服务是否可访问，不等同于对每一首歌曲的播放地址作保证；遇到搜索成功但播放失败的情况，仍由播放时的自动换源机制继续尝试其它音源。JS 音源的远程脚本仍建议保留本地备份，以应对代理或上游地址暂时不可用。

### `[notification]` 通知

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `enable` | `true` | Linux / Windows / macOS 桌面系统通知 |
| `inApp` | `true` | TUI 内浮动 toast |
| `inAppTimeout` | `4` | toast 停留秒数，运行时限制 1-60 |
| `albumCover` | `true` | Linux / macOS 桌面通知附带专辑封面 |
| `trackChange` | `true` | 切歌时发送通知 |

### `[integration]` 桌面集成

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `mpris` | `true` | Linux MPRIS 服务（Waybar、playerctl、媒体键），修改后重启生效 |
| `smtc` | `true` | Windows SMTC 服务（硬件媒体键、系统媒体浮层），修改后重启生效 |
| `now_playing` | `true` | macOS Now Playing 服务（触摸栏、控制中心、耳机媒体键），修改后重启生效 |
| `listenbrainz_token` | `""` | ListenBrainz 用户 token（listenbrainz.org 头像 → User Profile）。填写后每首歌开始播放满 30 秒提交一条听歌记录；留空关闭 |

### `[local_music]` 本地音乐

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `enabled` | `true` | 是否启用本地音乐 |
| `paths` | `[]` | 音乐目录列表，可多个 |
| `max_depth` | `0` | 扫描深度，0 为不限制 |

### `[download]` 音乐下载

下载逻辑参考 [MusicBot-Go](https://github.com/liuran001/MusicBot-Go) 的下载服务：先探测音源是否支持
Range，大文件走多线程分片，落盘后校验字节数，网络类失败按指数退避重试，完整性错误不重试。

| 字段 | 默认值 | 说明 |
|------|--------|------|
| `dir` | `""` | 下载目录；留空表示 `~/Music/voicefox`，没有音乐目录时退回 `~/Downloads/voicefox`，支持 `~/` |
| `quality` | 跟随播放音质 | 下载音质：`128k` / `320k` / `flac` / `flac24bit` |
| `filename_template` | `"{singer} - {name}"` | 文件名模板，支持 `{name}` `{singer}` `{album}` `{source}` `{quality}`；扩展名按实际音频格式追加 |
| `concurrency` | `4` | 单个文件的分片并发数（1-16） |
| `concurrent_songs` | `2` | 同时下载的歌曲数量（1-8） |
| `multipart` | `true` | 是否启用多线程分片下载 |
| `multipart_min_size_mb` | `5` | 达到该体积（MB）且音源支持 Range 时才分片 |
| `max_retries` | `3` | 网络类失败的最大重试次数（0-10）；完整性错误直接失败 |
| `verify_size` | `true` | 校验落盘字节数与音源声明大小是否一致 |
| `skip_existing` | `true` | 目标文件已存在时跳过下载 |
| `write_tags` | `true` | 写入标题、歌手、专辑标签 |
| `embed_cover` | `true` | 把封面嵌入音频标签 |
| `save_lyric` | `true` | 写出同名 `.lrc` 文件并内嵌歌词 |

下载时的行为说明：

- **换源**：解析播放地址失败时，若 `source.auto_toggle` 为 `true`，会自动尝试其它音源的同曲匹配。
- **临时文件**：下载先写同目录下的 `.<文件名>.part`，校验通过后原子改名，中断不会留下半截成品文件。
- **候选地址**：下载失败时先换同一个资源的备用地址（例如网易云 `m8/m801/m804/m704` 节点会被改写为 `m7/m701`），仍失败则从下一个 JS 音源/音源重新解析地址，最多尝试 3 次。
- **格式校正**：落盘后按文件头魔数校正扩展名，避免 CDN 返回的扩展名与内容不符。
- **完整性复核**：落盘后再校验一次内容确实是音频，且时长与音源信息（容差 3 秒或 5%，长的那侧再加 1.5 秒）一致，明显不符的下载会被删除并换源重试。
- **封面压缩**：封面超过 2MB 时先缩到 640px 的 JPEG 再嵌入，避免音频文件被大图撑大。
- **文件名**：模板渲染后替换 `/ \ ? * : | < > "` 等非法字符，截断到 180 字节（按 UTF-8 边界），重名时追加 ` (2)`。
- **进度**：`Ctrl+O` 打开下载面板查看进度、取消任务或清理记录。
- **入库**：下载目录若位于 `[local_music]` 的 `paths` 之内，新文件会被目录监听自动扫描入库（默认 `dir` 是 `~/Music/voicefox`，通常已在本地音乐目录内）。
- **歌词**：只写入可识别的标准 LRC；某些音源返回的私有 JSON 格式会被跳过，逐字歌词会先转成 LRC。
- **排查**：每条下载的最终路径都会写成 `download finished: 歌名 -> 路径` 记入 `~/.config/voicefox/voicefox.log`。

### `[theme]` 主题

默认主题是 Catppuccin Mocha 配色，约 30 个颜色字段（`accent`、`text`、`base`、`surface_*`、`overlay_*`、`subtext_*` 及语义色等），全部为十六进制颜色字符串。不配置该节即使用默认主题；完整字段可从生成的默认配置文件中查看。

## 数据文件

用户数据与配置分离，存放在 `~/.config/voicefox/data/`：

| 文件 | 内容 |
|------|------|
| `favorites.json` | 收藏的歌曲 |
| `favorite_playlists.json` | 收藏的歌单 |
| `custom_playlists.json` | 自建歌单 |
| `history.json` | 播放历史 |
| `playback_state.json` | 上次播放队列与进度 |
| `backups/` | 导入数据前的自动备份 |

导出/导入均为版本化 JSON，写入使用原子替换；收藏、历史和自建歌单也可以通过 `voicefox --export-data` / `--import-data` 在命令行完成。

## 键位配置

voicefox 支持通过配置文件自定义快捷键，无需修改代码。未在配置中指定的键位保持默认行为，因此你只需要修改想要改变的键位即可。

### 键位格式

| 格式 | 示例 | 说明 |
|------|------|------|
| 单字符 | `"q"` `"n"` `"j"` | 字母、数字、标点 |
| 特殊键 | `"Space"` `"Tab"` `"Esc"` `"Enter"` `"Backspace"` | 功能键名 |
| 方向键 | `"Up"` `"Down"` `"Left"` `"Right"` | 方向键 |
| 翻页键 | `"PageUp"` `"PageDown"` `"Home"` `"End"` | 翻页和跳转 |
| 功能键 | `"F1"` ~ `"F12"` | F1 到 F12 |
| 组合键 | `"Ctrl+l"` `"Shift+Tab"` `"Alt+Enter"` | Ctrl / Shift / Alt 组合 |

键名不区分大小写，`"k"` 和 `"K"` 效果相同。

### 全局可配置动作

在 `[keybindings.global]` 下配置，以下动作在所有页面都生效：

| 配置项 | 默认值 | 功能 |
|--------|--------|------|
| `global_quit` | `"q"` | 退出应用 |
| `global_play_pause` | `"Space"` | 播放 / 暂停 |
| `global_next_track` | `"n"` | 下一首 |
| `global_prev_track` | `"b"` | 上一首 |
| `global_cycle_mode` | `"m"` | 切换播放模式 |
| `global_seek_forward` | `"]"` | 队列页面快进 5 秒 |
| `global_seek_backward` | `"["` | 队列页面后退 5 秒 |
| `global_volume_up` | `"."` | 音量增加 |
| `global_volume_down` | `","` | 音量减少 |
| `global_next_tab` | `"Tab"` | 下一个标签页 |
| `global_prev_tab` | `"Shift+Tab"` | 上一个标签页 |
| `global_go_to_main` | `"Esc"` | 自定义返回主界面动作；默认裸 `Esc` 由当前页面消费 |
| `global_toggle_favorite` | `"Ctrl+l"` | 收藏 / 取消收藏当前播放中的歌曲 |

### 页面级可配置动作

在 `[keybindings.pages.<页面名>]` 下配置。以下动作只在对应页面生效。

**通用列表动作**（搜索、队列、排行榜、歌单、收藏、历史、本地音乐页面支持）：

| 配置项 | 默认值 | 功能 |
|--------|--------|------|
| `list_select_up` | `"k"` | 选择上一项 |
| `list_select_down` | `"j"` | 选择下一项 |
| `list_select_first` | `"g"` | 跳到第一项 |
| `list_select_last` | `"G"` | 跳到最后一项 |
| `list_page_up` | `"Ctrl+u"` | 向上翻页 |
| `list_page_down` | `"Ctrl+d"` | 向下翻页 |
| `list_activate` | `"Enter"` 或 `"l"` | 播放 / 进入 / 激活 |
| `list_toggle_favorite` | `"f"` | 收藏 / 取消收藏当前选中的歌曲或歌单 |
| `list_go_back` | `"Esc"` | 返回 / 退出 |
| `list_add_to_queue` | `"a"` | 添加到队列尾部 |
| `list_add_to_queue_next` | `"A"` | 插到下一首播放 |

**搜索页面专用**：

| 配置项 | 默认值 | 功能 |
|--------|--------|------|
| `search_input_mode` | `"i"` | 进入搜索输入模式 |
| `search_start` | `"Enter"` | 开始搜索 / 播放结果 |
| `search_toggle_aggregate` | `"v"` | 切换聚合 / 单音源搜索 |
| `search_cycle_source_prev` | `"Left"` | 切换上一个音源 |
| `search_cycle_source_next` | `"Right"` | 切换下一个音源 |

**收藏页面专用**：

| 配置项 | 默认值 | 功能 |
|--------|--------|------|
| `favorites_filter` | `"/"` | 进入过滤模式 |
| `favorites_remove` | `"d"` | 取消收藏选中歌曲 |
| `list_cycle_sort` | `"s"` | 切换排序方式 |

**历史页面专用**：

| 配置项 | 默认值 | 功能 |
|--------|--------|------|
| `history_filter` | `"/"` | 进入过滤模式 |
| `list_cycle_sort` | `"s"` | 切换排序方式 |

**本地音乐页面专用**：

| 配置项 | 默认值 | 功能 |
|--------|--------|------|
| `local_rescan` | `"r"` | 重新扫描本地目录 |
| `local_delete` | `"d"` | 删除选中文件（弹出确认） |
| `local_filter` | `"/"` | 进入过滤模式 |
| `list_cycle_sort` | `"s"` | 切换排序方式 |

**设置页的操作方式**：

设置页不再把每个设置项绑到一个字母或功能键上，而是**分类 + 行光标**：

- `←` / `→`：切换分类（窄屏先选分类、`Enter` 进入、`Esc` 返回）
- `↑` / `↓`：移动设置行光标；`Enter` 执行 / 打开取值菜单；`Space` 快速切换开关
- 鼠标：点分类切换、点行激活、点开关切换、点取值行打开菜单、点内嵌列表条目选中
- 取值类设置（主题 / 音质 / 播放模式 / 默认音源 / 解析策略 / 均衡器 / 状态栏字段 / 音源开关 / 歌词偏移）统一弹出带 `✓` 当前值的选择菜单

只有分类、导航与极少数内嵌列表操作键留在本页（`a` / `d` / `h` / `r`，且仅在对应列表获得焦点时生效）。
`[keybindings.pages.settings]` 里的 `settings_*` 键位仍然被配置系统接受（用于兼容既有配置文件与公共 API），
但设置页不再拦截它们，因此这些绑定不会再在设置页触发动作。

### 配置示例

以下示例只修改了部分键位，其余未指定的键位保持默认：

```toml
[keybindings.global]
global_next_track = "k"

[keybindings.pages.search]
list_select_up = "e"
list_select_down = "n"

[keybindings.pages.settings]
settings_cycle_playback_speed = "Alt+s"
settings_cycle_equalizer_preset = "Alt+e"
```

### 页面名列表

`[keybindings.pages.<页面名>]` 中的 `<页面名>` 必须是以下之一：

- `main` — 队列页面（主页）
- `search` — 搜索页面
- `leaderboard` — 排行榜页面
- `playlists` — 热门歌单页面
- `favorites` — 收藏页面
- `history` — 历史页面
- `local` — 本地音乐页面
- `settings` — 设置页面

---

返回 [README](../README.md)

## 0.3.12 平台目录与快捷键补充

voicefox 使用 `dirs` 提供的平台目录：数据使用 data directory，配置/会话使用 config directory。Windows 不再使用手写 `.config/voicefox` 路径。

- Linux 数据：`$XDG_DATA_HOME/voicefox` 或系统默认数据目录
- macOS 数据：`~/Library/Application Support/voicefox`
- Windows 数据：`%LOCALAPPDATA%\voicefox`

快捷键支持普通键、方向键、功能键以及 Ctrl/Shift/Alt 组合。完整默认绑定见 [`../KEYBINDINGS.md`](../KEYBINDINGS.md)。

当前内置在线音源：酷我、酷狗、QQ、网易云、咪咕、哔哩哔哩、千千、JOOX、5sing、Jamendo、Apple Music、汽水；另有本地音源和可动态加载的 lx-music JS 音源。能力矩阵见 [`USER_GUIDE.md`](USER_GUIDE.md)。
