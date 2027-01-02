<div align="center">

<p align="center">
  <a href="https://github.com/jinghuashang/Hydrogen-Music" target="_blank">
    <img src="img/icon.png" alt="Hydrogen Music" width="112" height="112" style="border-radius: 24px;" />
  </a>
</p>

<h1 align="center" style="border-bottom: none;">Hydrogen Music</h1>

<p align="center">
  基于 Electron + Vue 3 的第三方网易云音乐客户端，支持桌面端、Web / NAS 私有网关与 Flutter Android 端。
</p>

<p align="center">
  <a href="https://github.com/vuejs/core"><img src="https://img.shields.io/badge/Vue-3.5-42b883.svg?style=flat-square&logo=vue.js" alt="Vue 3.5" /></a>
  <a href="https://vitejs.dev/"><img src="https://img.shields.io/badge/Vite-8.x-646cff.svg?style=flat-square&logo=vite" alt="Vite 8" /></a>
  <a href="https://www.electronjs.org/"><img src="https://img.shields.io/badge/Electron-44.x-47848F.svg?style=flat-square&logo=electron" alt="Electron" /></a>
  <a href="https://pinia.vuejs.org/"><img src="https://img.shields.io/badge/Pinia-4.x-ffd859.svg?style=flat-square&logo=pinia" alt="Pinia" /></a>
  <a href="https://github.com/jinghuashang/Hydrogen-Music/releases"><img src="https://img.shields.io/github/v/release/jinghuashang/Hydrogen-Music?style=flat-square&color=blue" alt="Release" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-green.svg?style=flat-square" alt="License" /></a>
  <a href="https://github.com/jinghuashang/Hydrogen-Music"><img src="https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Android%20%7C%20Web%2FNAS-orange.svg?style=flat-square" alt="Platform" /></a>
  <a href="./README-Android.md"><img src="https://img.shields.io/badge/Android-Flutter-02569B.svg?style=flat-square&logo=flutter" alt="Android Flutter" /></a>
</p>

<p align="center">
  <a href="#-功能">✨ 功能</a> ·
  <a href="#-界面预览">🖼️ 界面预览</a> ·
  <a href="#-多端形态与能力矩阵">📊 多端能力</a> ·
  <a href="#-下载与安装">📦 下载安装</a> ·
  <a href="#-web--nas-部署">🌐 私有部署</a> ·
  <a href="#-本地开发">🛠️ 本地开发</a> ·
  <a href="#-致谢">💖 致谢</a>
</p>

</div>

> 本项目衍生自 [Kaidesuyo/Hydrogen-Music](https://github.com/Kaidesuyo/Hydrogen-Music)，在其基础上重构了 Web / NAS 双模网关、UNM 音质调度、一起听、桌面/任务栏歌词以及独立 Flutter Android 客户端。

---

## ✨ 功能

### 🔍 发现、曲库与账号
- **首页与发现**：首页轮播图、推荐歌单、新歌速递、每日推荐歌曲、12+ 官方排行榜及歌单分类浏览。
- **多维搜索**：支持单曲、专辑、歌手、歌单与 MV 检索，可配置单页返回数量。
- **账号与音乐库**：支持扫码、手机、邮箱与 Cookie 登录；管理个人创建/收藏歌单、红心歌曲、收藏专辑/歌手/MV、网易云盘（浏览、播放与上传）以及最近一周 / 所有时间维度的个人听歌排行。

### 🎵 播放、歌词与解锁
- **音质与播放控制**：基于 Howler 音频驱动，支持标准 / 较高 / 极高 / 无损（FLAC）/ Hi-Res 音质切换，提供顺序、列表循环、单曲循环与随机播放模式，支持队列管理、封面模糊背景与睡眠定时（倒计时淡出暂停）。
- **歌词系统**：支持逐行/逐字滚动歌词、点击跳转、双语翻译与罗马音/拼音注音、酷狗歌词自动补全、字号与间奏调节，以及独立的悬浮桌面歌词窗口和 Windows 任务栏嵌入歌词。
- **多源解锁（UNM）**：内置 `@unblockneteasemusic/server`，在官方音源不可用或仅限试听时，自动匹配酷我、酷狗、QQ、咪咕、Bilibili、波点等音源并优先选取最高可用码率（`SELECT_MAX_BR`）。

### 📻 特色模式与工具
- **Heartbeat 心动模式**：独立的私人 FM 播放界面，集成动态背景、全屏滚动歌词（翻译/罗马音开关）、进度拖拽、音量滑块、睡眠定时、红心收藏与跳过。
- **一起听（双人同步）**：支持创建或通过邀请链接/房间号加入房间，自动恢复账号已有房间；3 秒轮询状态、30 秒心跳保活、回声过滤与同步滚动歌词。
- **Bilibili MV**：支持歌曲关联 Bilibili 视频搜索与解析，内置 Plyr 播放器，支持播放页视频背景切换与视频下载。
- **听歌识曲**：内置本地 WebAssembly 声学指纹模块（`afp.wasm`），通过麦克风录音识别当前环境歌曲。

### 💻 本地曲库、桌面集成与多端形态
- **本地音乐与下载**：基于 `music-metadata` 与 `node-taglib-sharp` 递归扫描本地文件夹，按文件夹/歌手/专辑分类并读取内嵌封面；支持单曲及批量下载，可选随歌保存封面、信息与歌词。
- **桌面端集成**：支持自定义应用内及系统全局快捷键（播放/暂停、切歌、音量、快进/后退 3 秒）、系统托盘与关闭行为设置、自定义字体，以及 GitHub Release 自动更新、镜像测速/代理与运行日志落盘。
- **多端覆盖**：提供 Windows / macOS 桌面端、Express Web/NAS 网关（支持服务端扫盘、SSE 推送与配置同步）、Vercel 静态托管，以及独立的 Flutter Android 客户端。

---

## 🖼️ 界面预览

<div align="center">

| 首页 | 歌词 |
| :---: | :---: |
| <img src="img/home.png" alt="首页" width="100%" /> | <img src="img/lyric2.png" alt="歌词" width="100%" /> |

| Heartbeat 心动模式 | 歌单详情 |
| :---: | :---: |
| <img src="img/FMradio.jpg" alt="Heartbeat 心动模式" width="100%" /> | <img src="img/playlist.png" alt="歌单详情" width="100%" /> |

| 排行榜 | 听歌排行 |
| :---: | :---: |
| <img src="img/ranking.jpg" alt="排行榜" width="100%" /> | <img src="img/musiccharts.jpg" alt="听歌排行" width="100%" /> |

| 一起听 | Bilibili MV |
| :---: | :---: |
| <img src="img/listen-together.png" alt="一起听" width="100%" /> | <img src="img/music_video.png" alt="Bilibili MV" width="100%" /> |

</div>

---

## 📊 多端形态与能力矩阵

Hydrogen Music 包含 **Electron 桌面端**、**Flutter Android 端** 与 **Web / NAS 网关端**（以及基于静态托管的 Vercel 模式）：

| 功能维度 | 桌面客户端 (Electron) | Android 客户端 (Flutter) | 私有云网关版 (Web / NAS) | Vercel 静态托管 |
| :--- | :---: | :---: | :---: | :---: |
| **网易云音乐播放** | ✅ | ✅ | ✅ | ✅ |
| **账号登录（扫码 / 手机 / Cookie）** | ✅ | ✅（含邮箱与网页登录） | ✅ | ✅ |
| **滚动歌词（翻译 / 罗马音）** | ✅ | ✅（翻译 ✅ / 罗马音 ❌） | ✅ | ✅ |
| **Heartbeat 心动模式（私人 FM）** | ✅ | ✅ | ✅ | ✅ |
| **一起听（双人同步房间）** | ✅ | ⚠️（基础房间，完整同步待补） | ✅ | ⚠️（需外部 API） |
| **官方排行榜单（12+ 榜单）** | ✅ | ✅ | ✅ | ✅ |
| **个人听歌排行（周榜 / 总榜）** | ✅ | ✅ | ✅ | ✅ |
| **Bilibili MV 播放** | ✅ | ⚠️（网易云 MV，非 Bilibili） | ✅ | ✅ |
| **UNM 多源音源解锁** | ✅（内置自启） | ⚠️（酷我 / 酷狗） | ✅（网关直连） | ⚠️（需外部后端） |
| **WASM 听歌识曲** | ✅ | ❌ | ✅ | ✅（需 HTTPS） |
| **本地音频扫描** | ✅（本地磁盘） | ❌ | ✅（NAS 磁盘） | ❌ |
| **音频下载管理** | ✅ | ❌ | ✅（服务端磁盘） | ❌ |
| **后台播放 / 系统媒体控制** | ✅ | ✅（`audio_service`） | ✅ | ✅ |
| **云盘浏览 / 播放** | ✅ | ⚠️（暂不支持上传） | ✅ | ✅ |
| **托盘 / 全局快捷键 / 桌面歌词** | ✅ | ❌ | ❌ | ❌ |
| **运行日志落盘** | ✅（`userData/logs`） | ⚠️（应用私有目录） | ✅（`data/logs`） | ❌ |

---

## 📦 下载与安装

### 💻 桌面客户端

前往 [GitHub Releases](https://github.com/jinghuashang/Hydrogen-Music/releases) 下载对应平台安装包：

- **Windows**：NSIS 安装包（`.exe`）、便携版（`.exe`）或压缩包（`.zip`）
- **macOS**：`.dmg` 或 `.zip`（Apple Silicon / Intel）

从 **v0.2.13** 起，在设置中切换到「预览版」渠道并检查更新，即可体验 [Rust 原生客户端](https://github.com/jinghuashang/Hydrogen-Music/tree/rust)。选择「下载独立版」，校验完成后点「打开目录」，手动运行 Windows 绿色版或解压 macOS 应用。独立版不会覆盖现有客户端，首次使用需重新登录。需要安装包或当前平台没有可校验的独立版时，可点「查看发布页」。正式版渠道不会推送 Rust 预览版。

### 📱 Android 客户端（Flutter）

Android 客户端基于 **Flutter**，使用纯 Dart 直连网易云接口，无需内置 Node 运行时或外部网关。

- **开源状态**：Android 端代码**暂不开源**，仅通过 Releases 发布安装包。
- **下载**：前往 [GitHub Releases](https://github.com/jinghuashang/Hydrogen-Music/releases) 下载 Flutter 版 `.apk`（当前预览：`v0.2.9 Preview 10057`）
- **应用内更新**：默认使用官方源（`mirror.jinghuashang.cn`）加速下载，可在「设置 → 更新」切换正式版 / 预览版渠道。
- **详情与截图**：见 [README-Android.md](./README-Android.md)
- **功能范围**：首页、搜索、歌单/专辑/艺人主页、每日推荐、私人 FM、排行榜、云盘浏览与播放、一起听（基础房间）、完整歌词、后台媒体控制、消息中心与私信回复、网易云 MV、关注的艺人及用户主页；暂不支持本地音乐、下载管理与听歌识曲。

---

## 🌐 Web / NAS 部署

适合部署在 NAS（群晖、QNAP、Unraid、TrueNAS）、家庭服务器或 Linux VPS。

### 🚀 Node.js 直接运行

```bash
git clone https://github.com/jinghuashang/Hydrogen-Music.git
cd Hydrogen-Music
npm install

# 构建 Web 静态资源
npm run web:build

# 启动网关服务（默认端口 37890）
npm run web:server
```

启动后在浏览器访问 `http://<服务器IP>:37890`。

### ⚙️ systemd 守护进程（Linux）

参考 `web/systemd/hydrogen-music-web.service.example`：

1. 将文件中的 `WorkingDirectory`、`ExecStart` 和 `User` 替换为实际路径和用户；
2. 复制到 `/etc/systemd/system/hydrogen-music-web.service`；
3. 执行 `sudo systemctl daemon-reload && sudo systemctl enable --now hydrogen-music-web`。

### ☁️ Vercel 部署

纯前端托管配置说明见 [VERCEL_DEPLOYMENT.md](./VERCEL_DEPLOYMENT.md)。

---

## 🛠️ 本地开发

**环境要求**：Node.js >= 18.0.0，npm >= 9.0.0

```bash
npm install
```

### 💻 桌面端

```bash
# 终端 1：启动 Vue 前端（http://localhost:5173）
npm run dev

# 终端 2：启动 Electron
npm start
```

### 🌐 Web 模式

```bash
# 终端 1：启动本地 Express 网关（端口 37890）
npm run web:server

# 终端 2：启动 Web 开发服务器（http://localhost:5174）
npm run web:dev
```

### 📦 打包

```bash
# 打包桌面端（产物位于 release/<version>/）
npm run dist

# 构建 Web 端静态资源（产物位于 web/dist/）
npm run web:build
```

---

## 📁 目录结构

```text
├── src/
│   ├── api/             # 网易云及 Bilibili 接口封装
│   ├── components/      # 通用 UI、播放器组件、歌词、视频弹窗
│   ├── desktopLyric/    # 桌面悬浮歌词窗口
│   ├── electron/        # Electron 主进程（IPC、托盘、快捷键、任务栏歌词、扫描、下载）
│   ├── server/          # NCM API 注入路由与 UNM 多源调度
│   ├── store/           # Pinia 状态管理（player / library / user / local / other）
│   ├── taskbar-lyric/   # Windows 任务栏嵌入歌词子页面
│   ├── utils/           # 请求封装、Howler 音频驱动、弹窗与权限工具
│   └── views/           # 页面视图（首页、心动 FM、听歌识曲、一起听、云盘、设置等）
├── web/
│   ├── client/          # Web 端入口与 windowApi 兼容层
│   ├── server/          # Express 网关（NCM API 代理、UNM、SSE、NAS 扫描）
│   ├── systemd/         # Linux systemd 服务示例
│   └── vite.config.mjs  # Web 构建配置
├── public/              # 静态资源与听歌识曲 WASM 模块（afp.wasm）
└── background.js        # Electron 主进程入口
```

---

## 📜 许可与声明

- 基于 [MIT License](./LICENSE) 开源。
- 本项目仅用于个人学习与技术交流，请勿用于商业或侵权用途；音乐及视听内容版权归网易云音乐、Bilibili 及各自版权方所有。

## 💖 致谢

- 上游项目：[Kaidesuyo/Hydrogen-Music](https://github.com/Kaidesuyo/Hydrogen-Music)
- 接口与服务：[NeteaseCloudMusicApiEnhanced/api-enhanced](https://github.com/neteasecloudmusicapienhanced/api-enhanced)、[Binaryify/NeteaseCloudMusicApi](https://github.com/Binaryify/NeteaseCloudMusicApi)、[SocialSisterYi/bilibili-API-collect](https://github.com/SocialSisterYi/bilibili-API-collect)
- 音源解锁：[UnblockNeteaseMusic/server](https://github.com/UnblockNeteaseMusic/server)
- 设计参考：[qier222/YesPlayMusic](https://github.com/qier222/YesPlayMusic)、Apple Music、网易云音乐
