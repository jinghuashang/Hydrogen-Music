<div align="center">
  <img src="img/icon.png" width="96" height="96" alt="Hydrogen Music" />
  <h1>Hydrogen Music · Rust</h1>
  <p>网易云音乐第三方客户端，也能离线管理和播放本地音乐。</p>
  <p>
    <a href="https://github.com/jinghuashang/Hydrogen-Music/releases/tag/rust-v0.3.0-preview.2"><strong>下载 v0.3.0 Preview 00002</strong></a> ·
    <a href="#第一次使用">第一次使用</a> ·
    <a href="#从源码构建">从源码构建</a> ·
    <a href="https://github.com/jinghuashang/Hydrogen-Music/tree/main">Electron 版</a>
  </p>
</div>

这里是 **`rust` 分支**。桌面界面由 egui 原生绘制，同一个程序还可以扫描曲库、启动 Web 网关。运行桌面版不需要 Node.js、Electron、WebView 或另行启动 API 服务。

## 下载与校验

**Windows 免安装运行**：下载 [Hydrogen.Music.0.3.0-preview.2.exe](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music.0.3.0-preview.2.exe)，双击即可启动。它是绿色单文件，不是 Setup 安装程序，不需要解压或另装 VC++ 运行库。默认仍在用户目录保存设置，登录凭据保存在系统凭据库中。

| 系统 | 下载 | 使用方法 |
| --- | --- | --- |
| Windows x64 | [Setup 安装版](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music.Setup.0.3.0-preview.2.exe) · [ZIP 压缩包](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-win.zip) | Setup 可选目录、创建快捷方式并支持卸载；ZIP 解压后运行 `Hydrogen Music.exe`。 |
| macOS · Apple Silicon | [DMG](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-arm64.dmg) · [ZIP](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-arm64-mac.zip) | 打开磁盘映像或解压，将 `Hydrogen Music.app` 拖到「应用程序」。 |
| macOS · Intel | [DMG](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-x64.dmg) · [ZIP](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-x64-mac.zip) | 操作与 Apple Silicon 版相同，请按处理器选择。 |
| Linux x64 | [DEB](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-linux-x64.deb) · [RPM](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-linux-x64.rpm) · [AppImage](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/Hydrogen.Music-0.3.0-preview.2-linux-x64.AppImage) | Ubuntu / Debian 系用 DEB，Fedora 系用 RPM；免安装选 AppImage。 |

这是预览版。Windows 程序没有发布者签名，macOS 包使用本地签名，未经 Apple 公证。若系统阻止打开，请先确认下载来源和校验值，或自行从源码构建。不要关闭系统安全保护。

从同一发布页下载 [SHA256SUMS.txt](https://github.com/jinghuashang/Hydrogen-Music/releases/download/rust-v0.3.0-preview.2/SHA256SUMS.txt)，在下载目录按文件名核对摘要：

```powershell
# Windows PowerShell
Get-FileHash .\Hydrogen.Music.0.3.0-preview.2.exe -Algorithm SHA256
```

```sh
# macOS：把文件名换成下载的版本
shasum -a 256 Hydrogen.Music-0.3.0-preview.2-arm64.dmg
# Linux：只核对当前目录中已下载的包
sha256sum --check --ignore-missing SHA256SUMS.txt
```

**Linux 安装**：以下命令三选一。程序面向带 ALSA 和图形桌面的 x86_64 系统，基于 Ubuntu 24.04 构建，需 glibc 2.39 或更高版本。DEB / RPM 安装后从应用菜单或 `hydrogen-music` 启动。

```sh
# Ubuntu / Debian
sudo apt install ./Hydrogen.Music-0.3.0-preview.2-linux-x64.deb
# Fedora
sudo dnf install ./Hydrogen.Music-0.3.0-preview.2-linux-x64.rpm
# AppImage：不用 sudo。没有 FUSE 时可在运行命令末尾加 --appimage-extract-and-run
chmod +x Hydrogen.Music-0.3.0-preview.2-linux-x64.AppImage
./Hydrogen.Music-0.3.0-preview.2-linux-x64.AppImage
```

Linux 使用窗口内快捷键，暂不支持系统托盘和全局快捷键。更新器提供 Windows 绿色版、macOS ZIP 或 Linux AppImage；使用安装版时，请从发布页下载对应安装包升级。

后续版本见 [Rust 预览版列表](https://github.com/jinghuashang/Hydrogen-Music/releases?q=rust-v)。在「设置 → 更新渠道」选择「预览版」后，点「检查更新」。客户端只识别 Rust 标签，按当前系统和架构匹配下载包，并校验文件长度与 SHA-256。已有配置保留原先选择的更新渠道。

**从 Preview 00001 升级**：此版内置更新器只识别不带版本号的旧文件名。下次收到更新提示时，请点「发布页」，按系统和架构手动下载带版本号的新包。无需重新下载当前版本。

## 第一次使用

**只听本地音乐**：将文件或文件夹拖入窗口，或按 `Ctrl+O`（macOS 为 `⌘O`）选取文件。要长期管理曲库，在「设置 → 本地目录」添加目录，然后从「我的音乐 → 本地管理」按目录、专辑或歌手浏览。右键「心动」可进入本地心动模式，不需要网易云账号。

**使用在线服务**：从头像进入登录页，可使用扫码、手机号或邮箱等方式登录。首页、排行榜、搜索、歌单、收藏、云盘、私人 FM 和一起听使用当前账号可用的服务。播放、试听和下载范围由服务端与账号权限决定。

**从旧版迁移**：Rust 版单独保存配置、播放队列和登录凭据。首次使用不会自动读取旧版账号。在「设置 → 导入旧版设置或队列」选择对应文件，登录需要重新完成。

| 旧版文件 | 导入内容 |
| --- | --- |
| `settings.json` | 音质、本地目录、歌词、快捷键等偏好 |
| `lastPlaylist.json` | 上次播放队列 |
| `musicVideo.json` | 在线歌曲关联的本地视频片段；请保留原始视频文件 |

## 播放与歌词

- 点击底部播放条的封面进入歌词页。点击歌词跳到对应时间，再点封面可查看歌曲详情。`Esc` 先关闭浮层，再返回上一页。
- 可分别开关译文、罗马音、歌词虚化和封面背景。桌面歌词和 Windows 任务栏歌词可以同时显示，分别设置字体、描边、对齐和逐字着色。
- 空格或 `F5` 播放 / 暂停。用 `Ctrl+Alt+L` 或托盘菜单切换桌面歌词锁定；应用内快捷键与全局快捷键可分别设置。
- 「听歌识曲」支持麦克风和音频文件，Windows 还可识别系统播放的声音。只有使用麦克风时才需要相应的系统权限。

### MV 和视频背景

原生播放器支持 H.264 MP4。可在 MV 页面播放、切换清晰度并保存完整视频。能否边下边播取决于视频索引位置和服务器是否支持按字节范围读取。

在歌词页的悬浮工具栏选择「添加视频」，打开本地 MP4，或粘贴哔哩哔哩链接 / BV 号并选择分 P 和清晰度。在线背景需先设置「音乐视频缓存目录」，且视频必须是当前账号能够访问的单文件 MP4。哔哩哔哩登录仅在本次运行中有效。

在音频轴选插入点，在视频轴拖动片段两端。左右键可微调 0.1 秒，上下键切换起止点。每段须超过 3 秒，同一首歌的片段不能重叠。点「添加该时间段」后可继续分段，最后点「添加至歌曲」。背景只显示画面，声音跟随歌曲。

## 从源码构建

安装 Rust stable 和平台链接工具。Windows 使用 MSVC 工具链，安装 Visual Studio 的「使用 C++ 的桌面开发」和 Windows SDK；macOS 安装 Xcode Command Line Tools；Ubuntu 安装 `build-essential pkg-config libasound2-dev libwayland-dev libdbus-1-dev nasm`。请从仓库根目录执行命令，编译时会嵌入仓库中的字体、图标和识曲模块。

```sh
git clone --branch rust --single-branch https://github.com/jinghuashang/Hydrogen-Music.git
cd Hydrogen-Music
cargo run --locked --manifest-path native/Cargo.toml -p hydrogen-music
cargo build --locked --release --manifest-path native/Cargo.toml -p hydrogen-music --bin hydrogen-music
```

优化构建输出在 `native/target/release/`，文件名为 `hydrogen-music.exe`（Windows）或 `hydrogen-music`（macOS）。桌面版不需要 `npm install`。命令行使用 `scan` 可将指定目录的曲库信息输出为 JSON：

```sh
cargo run --locked --manifest-path native/Cargo.toml -p hydrogen-music -- scan "./Music"
```

### Web / NAS 网关

直接运行桌面程序的 `serve` 子命令，或用以下命令构建并运行不含桌面界面的网关：

```sh
cargo run --locked --manifest-path native/Cargo.toml -p hydrogen-music --no-default-features -- serve
```

默认访问 [http://127.0.0.1:37890](http://127.0.0.1:37890)。内置网页可浏览曲库、搜索、查看排行、播放和查看歌词，不提供桌面端的系统集成界面。

| 环境变量 | 用途 |
| --- | --- |
| `HYDROGEN_MUSIC_DIR` | 服务器音乐目录的绝对路径 |
| `HYDROGEN_DATA_DIR` | 独立的数据目录；桌面与网关命令均可使用 |
| `HYDROGEN_WEB_USER` / `HYDROGEN_WEB_PASSWORD` | HTTP 基本认证，用户名默认 `hydrogen`。监听非回环地址或设置反向代理主机时必须提供密码 |
| `HYDROGEN_WEB_HOST` | 反向代理的公开主机名，可带端口，不含协议或路径 |

跨主机访问时请通过 HTTPS 反向代理提供服务。不要把密码、Cookie 或个人配置放进仓库。

## 维护与发版

- [桌面端与网关](native/hydrogen/src/) · [曲库扫描核心](native/music-core/src/) · [Rust 工作区](native/Cargo.toml)
- [Rust Preview 工作流](.github/workflows/rust-preview.yml) · [构建记录](https://github.com/jinghuashang/Hydrogen-Music/actions/workflows/rust-preview.yml)

预览版本以 [桌面包清单](native/hydrogen/Cargo.toml) 为准，提交时同步更新 `native/Cargo.lock`。例如 `0.3.0-preview.1` 显示为 `v0.3.0 Preview 00001`。构建号仅在显示时补零。

将提交推至 `rust`。打包脚本或工作流有变更时，先等分支验包通过，再为同一提交创建带发布说明的附注标签（如 `rust-v0.3.0-preview.2`）并推送。用 `git tag -a --cleanup=verbatim` 保留说明中的 Markdown 标题。分支推送不会发包。标签工作流核对分支和版本，复用同一提交近期通过的构建或重新构建。Windows、两种 macOS 架构和 Linux 的 10 个下载包全部就绪后，连同校验清单发布为 **Pre-release**，不替换正式版 Latest。后续预览请递增构建号，不要移动已发布的标签。

## 许可与致谢

本项目衍生自 [Kaidesuyo/Hydrogen-Music](https://github.com/Kaidesuyo/Hydrogen-Music)，代码采用 [MIT 许可证](LICENSE)。原生界面采用 [egui](https://github.com/emilk/egui)，音频播放采用 [Rodio](https://github.com/RustAudio/rodio)。字体子集遵循 [Noto Sans](native/hydrogen/assets/NotoSans-OFL.txt) 和 [Noto Sans KR](native/hydrogen/assets/NotoSansKR-OFL.txt) 的授权条款。

本项目与网易云音乐、哔哩哔哩无官方关联。音乐、视频、封面及歌词的权利归各自权利人所有，请仅使用有权访问的内容。
